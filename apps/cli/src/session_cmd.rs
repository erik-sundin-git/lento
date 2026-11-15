// SPDX-License-Identifier: GPL-3.0-or-later
//! `slowdown session show|set` (SPEC-CLI-013). `set` validates values exactly like the
//! flags do (it builds the same `Processing` and runs the same resolver).

use std::path::Path;
use std::str::FromStr;

use serde_json::{Value, json};
use slowdown_session::Session;
use slowdown_types::{Pitch, Quality, Speed, Time};

use crate::args::{Global, Processing, SessionCmd, SnapArg};
use crate::exit::{CliError, Exit};
use crate::practice;
use crate::sess::{self, SessionCtx};

pub fn run(g: &Global, cfg: &slowdown_config::Config, c: &SessionCmd) -> Result<Exit, CliError> {
    match c {
        SessionCmd::Show { file } => show(g, cfg, file),
        SessionCmd::Set { file, pairs } => set(g, cfg, file, pairs),
    }
}

fn open(g: &Global, cfg: &slowdown_config::Config, file: &Path) -> Result<SessionCtx, CliError> {
    if !file.is_file() {
        slowdown_engine::probe(file)?; // exit 3 with the usual message
        return Err(CliError::Other(format!("{} is not a file", file.display())));
    }
    sess::open(g, cfg, file)?
        .ok_or_else(|| CliError::Usage("session commands cannot be used with --no-session".into()))
}

fn show(g: &Global, cfg: &slowdown_config::Config, file: &Path) -> Result<Exit, CliError> {
    let c = open(g, cfg, file)?;
    for w in &c.warnings {
        eprintln!("slowdown: warning: {w}");
    }
    let text = if g.json {
        serde_json::to_string_pretty(&doc(&c.session, c.existed))
            .map_err(|e| CliError::Other(e.to_string()))?
            + "\n"
    } else if c.existed {
        text(&c.session)
    } else {
        "no session stored\n".to_string()
    };
    crate::write_stdout(&text)?;
    Ok(Exit::Success)
}

fn num<T: FromStr>(key: &str, v: &str) -> Result<T, CliError> {
    v.parse()
        .map_err(|_| CliError::Usage(format!("bad value {v:?} for {key}")))
}

fn set(
    g: &Global,
    cfg: &slowdown_config::Config,
    file: &Path,
    pairs: &[String],
) -> Result<Exit, CliError> {
    let c = open(g, cfg, file)?;
    let info = slowdown_engine::probe(file)?;
    let mut s = c.session.clone();
    let mut p = Processing::default();
    let mut warnings = Vec::new();
    let mut clear_loop = false;
    for pair in pairs {
        let (k, v) = pair.split_once('=').ok_or_else(|| {
            CliError::Usage(format!("expected key=value, got {pair:?} (e.g. speed=70%)"))
        })?;
        let usage = |e: slowdown_types::ParseError| CliError::Usage(e.to_string());
        match k.replace('_', "-").as_str() {
            "speed" => {
                let c = Speed::parse(v).map_err(usage)?;
                warnings.extend(c.warning.map(|w| w.to_string()));
                s.playback.speed = c.value.ratio();
            }
            "pitch" => {
                let c = Pitch::parse(v).map_err(usage)?;
                warnings.extend(c.warning.map(|w| w.to_string()));
                s.playback.pitch_semitones = c.value.semitones();
                s.playback.cents = c.value.cents();
            }
            "quality" => {
                let q = Quality::ALL.into_iter().find(|q| q.name() == v);
                let q = q.ok_or_else(|| CliError::Usage("quality is best or fast".into()))?;
                s.playback.stretch_quality = Some(q.name().into());
            }
            "bypass" => s.playback.bypass = num("bypass", v)?,
            "loop" if v == "none" => clear_loop = true,
            "loop" => p.loop_ = Some(v.into()),
            "pre-roll" => p.pre_roll = Some(v.into()),
            "gap" => p.gap = Some(v.into()),
            "count-in" => p.count_in = Some(num(k, v)?),
            "beats-per-loop" => p.beats_per_loop = Some(num(k, v)?),
            "bpm" => p.bpm = Some(num(k, v)?),
            "downbeat" => p.downbeat = Some(v.into()),
            "beats-per-bar" => p.beats_per_bar = Some(num(k, v)?),
            "snap" => {
                p.snap = Some(match v {
                    "beat" => SnapArg::Beat,
                    "bar" => SnapArg::Bar,
                    "off" => SnapArg::Off,
                    _ => return Err(CliError::Usage("snap is beat, bar or off".into())),
                });
            }
            _ => {
                return Err(CliError::Usage(format!(
                    "unknown session key {k:?}; known: speed, pitch, quality, bypass, loop, \
                     pre-roll, gap, count-in, beats-per-loop, bpm, downbeat, beats-per-bar, snap"
                )));
            }
        }
    }
    let known = info.duration_secs().or(s.media.duration_s);
    if known.is_none() && (p.loop_.is_some() || p.downbeat.is_some()) {
        return Err(CliError::Usage(
            "the song length is unknown, so loop and downbeat cannot be checked".into(),
        ));
    }
    if clear_loop && p.loop_.is_some() {
        return Err(CliError::Usage(
            "loop=none contradicts another loop=".into(),
        ));
    }
    let duration = Time::from_secs(known.unwrap_or(0.0));
    let pr = practice::resolve(&p, Some(&s), duration, &mut warnings)?;
    sess::record_practice(&mut s, &pr);
    if clear_loop {
        s.temp_loop = None;
    }
    s.media.title = info.title.clone().or(s.media.title);
    s.media.duration_s = info.duration_secs().or(s.media.duration_s);
    s.media.sample_rate = Some(info.sample_rate);
    if g.quiet == 0 {
        for w in c.warnings.iter().chain(&warnings) {
            eprintln!("slowdown: warning: {w}");
        }
    }
    sess::save(&c, &s)?;
    if g.json {
        let d = serde_json::to_string_pretty(&doc(&s, true))
            .map_err(|e| CliError::Other(e.to_string()))?;
        crate::write_stdout(&(d + "\n"))?;
    }
    Ok(Exit::Success)
}

fn round1(x: f64) -> f64 {
    (x * 10.0).round() / 10.0
}

/// A stable, path-free view of a session (schema 1).
fn doc(s: &Session, stored: bool) -> Value {
    if !stored {
        return json!({"schema": 1, "status": "none", "session": null});
    }
    let pb = &s.playback;
    json!({
        "schema": 1,
        "status": if stored { "stored" } else { "none" },
        "playback": {
            "speed_percent": round1(pb.speed * 100.0),
            "pitch_cents": pb.pitch_semitones * 100 + pb.cents,
            "quality": pb.stretch_quality,
            "bypass": pb.bypass,
        },
        "loop": s.temp_loop.as_ref().map(|l| json!({
            "a": l.a, "b": l.b, "beat_timed": l.beat_timed, "enabled": l.enabled })),
        "tempo": s.tempo.as_ref().map(|t| json!({
            "bpm": t.bpm, "downbeat_s": t.downbeat_s, "beats_per_bar": t.beats_per_bar,
            "snap": t.snap, "snap_unit": t.snap_unit })),
        "practice": {
            "pre_roll_s": s.practice.pre_roll_s, "gap_s": s.practice.gap_s,
            "count_in_beats": s.practice.count_in_beats },
        "loops": s.loops.iter().map(|l| json!({
            "name": l.name, "a": l.a, "b": l.b, "slot": l.slot })).collect::<Vec<_>>(),
        "markers": s.markers.iter().map(|m| json!({"t": m.t, "label": m.label})).collect::<Vec<_>>(),
    })
}

fn text(s: &Session) -> String {
    let d = doc(s, true);
    let pb = &d["playback"];
    let mut out = format!(
        "Speed:    {}%\nPitch:    {} cents\nQuality:  {}\nBypass:   {}\n",
        pb["speed_percent"],
        pb["pitch_cents"],
        pb["quality"].as_str().unwrap_or("default"),
        pb["bypass"]
    );
    out += &match &s.temp_loop {
        Some(l) => format!(
            "Loop:     {:.3} s to {:.3} s{}\n",
            l.a,
            l.b,
            if l.beat_timed { " (beat-timed)" } else { "" }
        ),
        None => "Loop:     none\n".into(),
    };
    out += &match &s.tempo {
        Some(t) => format!(
            "Tempo:    {} bpm, downbeat {:.3} s, {} beats per bar, snap {}\n",
            t.bpm,
            t.downbeat_s,
            t.beats_per_bar,
            if t.snap {
                t.snap_unit.as_deref().unwrap_or("beat")
            } else {
                "off"
            }
        ),
        None => "Tempo:    none\n".into(),
    };
    let pr = &s.practice;
    out += &format!(
        "Practice: pre-roll {} s, gap {} s, count-in {} beats\nLoops:    {}\nMarkers:  {}\n",
        pr.pre_roll_s,
        pr.gap_s,
        pr.count_in_beats,
        s.loops.len(),
        s.markers.len()
    );
    out
}
