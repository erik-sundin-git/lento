// SPDX-License-Identifier: GPL-3.0-or-later
//! `slowdown render` / `export` (SPEC-CLI-010): flags to `slowdown_render::export`,
//! progress (SPEC-CLI-001 AC3, SPEC-CLI-010 AC4) and Ctrl-C.

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::Duration;

use serde_json::json;
use slowdown_engine::GapLen;
use slowdown_render::{
    DEFAULT_TEMPLATE, Dither, ExportJob, Format, LoopExport, NameFields,
    Progress as RenderProgress, Settings, Tags,
};
use slowdown_types::{Speed, Time, TimeRef};

use crate::args::{Global, OutType, Progress, RenderArgs, Tags as TagsArg};
use crate::exit::{CliError, Exit};
use crate::practice::{self, Ctx};
use crate::sess::{self, SessionCtx};
use crate::signal::INTERRUPTED;

pub fn run(g: &Global, r: &RenderArgs, cfg: &slowdown_config::Config) -> Result<Exit, CliError> {
    let file = r.input.display().to_string();
    let to_stdout = r.output.as_deref() == Some(Path::new("-"));
    let events = Events {
        json: g.json,
        stderr: to_stdout,
        progress: !matches!(g.progress, Progress::Never),
    };
    let res = render(g, r, cfg, &events, to_stdout);
    if let (true, Err(e)) = (g.json, &res) {
        events.emit(&json!({"event": "error", "file": file, "code": e.exit().code(), "message": e.to_string()}));
    }
    res
}

fn render(
    g: &Global,
    r: &RenderArgs,
    cfg: &slowdown_config::Config,
    events: &Events,
    to_stdout: bool,
) -> Result<Exit, CliError> {
    reject_unsupported(r)?;
    let p = &r.processing;
    let range_flags = range_refs(p)?;
    if p.loop_.is_some() && (range_flags.0.is_some() || range_flags.1.is_some()) {
        return Err(CliError::Usage(
            "--loop cannot be combined with --range, --from or --to".into(),
        ));
    }
    let (dither, bits) = (
        parse_dither(r.dither.as_deref().or(cfg.render.dither.as_deref()))?,
        r.bits.as_deref().or(cfg.render.bits.as_deref()),
    );
    let out_is_dir = r.output.as_deref().is_some_and(Path::is_dir);
    let format = pick_format(r.kind, bits, r.output.as_deref(), to_stdout, out_is_dir)?;
    refuse_terminal(to_stdout, std::io::stdout().is_terminal())?;

    crate::signal::install();
    let (info, job) = slowdown_engine::start_decode(&r.input)?;
    let sctx = SessionCtx::open(g, cfg, &r.input)?;
    let session = sctx.as_ref().map(|c| &c.session);
    let eff = cfg.resolve(sctx.as_ref().and_then(SessionCtx::layer).as_ref());
    let bypass = p.bypass
        || sctx
            .as_ref()
            .is_some_and(|c| c.existed && c.session.playback.bypass);
    let has_range = range_flags.0.is_some() || range_flags.1.is_some();
    let needs_duration = has_range
        || r.dry_run
        || r.save
        || p.loop_.is_some()
        || p.downbeat.is_some()
        || p.bpm.is_some() && (p.pre_roll.is_some() || p.gap.is_some());
    let duration = if needs_duration {
        Time::from_secs(known_duration(&info, &job)?)
    } else {
        Time::ZERO
    };

    let mut settings = Settings {
        speed: eff.speed.value,
        pitch: eff.pitch.value,
        quality: eff.quality.value,
        bypass,
        offline_stretch: r.offline_stretch,
        ..Settings::default()
    };
    let ctx = Ctx { duration, session };
    settings.range = resolve_range(range_flags, &ctx, g.quiet == 0)?;
    let mut warnings = sctx.as_ref().map_or_else(Vec::new, |c| c.warnings.clone());
    let pr = practice::resolve(p, session, duration, &mut warnings)?;
    if g.quiet == 0 {
        for w in &warnings {
            eprintln!("slowdown: warning: {w}");
        }
    }
    if let Some(l) = &pr.loop_ {
        let mut x = LoopExport::new(l.region, r.repeat.unwrap_or(1));
        x.beat_secs = pr.beat_secs();
        x.pre_roll = pr.pre_roll_s;
        if pr.count_in > 8 && g.quiet == 0 {
            eprintln!(
                "slowdown: warning: count-in {} clamped to 8 beats",
                pr.count_in
            );
        }
        x.count_in = pr.count_in.min(8) as u8;
        x.pre_roll_every_pass = pr.every_pass;
        x.count_in_every_pass = pr.every_pass;
        // A gap given in beats keeps time with the speed (beats / speed), as live.
        let in_beats = |f: &Option<String>| {
            f.as_deref()
                .is_some_and(|v| v.trim().ends_with('b') || v.trim().ends_with("bar"))
        };
        // The beat count is the span over the beat the chain uses (`x.beat_secs`).
        x.gap = (pr.gap_s > 0.0).then(|| match x.beat_secs {
            Some(beat) if in_beats(&p.gap) => GapLen::Beats(pr.gap_s / beat),
            _ => GapLen::Seconds(pr.gap_s),
        });
        if x.beat_secs.is_none()
            && (x.count_in > 0 || matches!(x.gap, Some(GapLen::Beats(_))))
            && g.quiet == 0
        {
            eprintln!(
                "slowdown: warning: the count-in and gaps in beats need a tempo: give --bpm or --beats-per-loop"
            );
        }
        // A recalled loop brings its stored speed unless --speed was given.
        if let (Some(sp), None) = (l.speed, &p.speed) {
            settings.speed = Speed::from_ratio(sp).value;
        }
        settings.loop_export = Some(x);
    } else if r.repeat.is_some() {
        return Err(CliError::Usage("--repeat needs --loop".into()));
    }
    let pcm = job.pcm().clone();

    let output = match &r.output {
        Some(o) if !out_is_dir && !to_stdout => o.clone(),
        other => {
            let dir = other
                .as_deref()
                .filter(|_| out_is_dir)
                .unwrap_or(Path::new("."));
            let stem = r
                .input
                .file_stem()
                .map_or_else(String::new, |s| s.to_string_lossy().into_owned());
            let mut fields = NameFields::for_settings(&stem, format.extension(), &settings, 1);
            let start = settings
                .loop_export
                .map(|x| x.region.a())
                .or(settings.range.map(|(a, _)| a))
                .map_or(0.0, Time::secs);
            fields.marker = session.and_then(|s| practice::marker_before(s, start));
            fields.loop_name = pr.loop_.as_ref().map(|l| {
                l.name.clone().unwrap_or_else(|| {
                    format!("{:.1}-{:.1}", l.region.a().secs(), l.region.b().secs())
                })
            });
            let template = r.name_template.as_deref().unwrap_or(DEFAULT_TEMPLATE);
            dir.join(slowdown_render::expand_name(template, &fields)?)
        }
    };
    if r.dry_run {
        let shown = if to_stdout { Path::new("-") } else { &output };
        return dry_run(g, r, &settings, format, dither, shown);
    }
    if r.save {
        save_session(sctx.as_ref(), &eff, bypass, &pr, &info, duration)?;
    }

    let tags =
        (!matches!(r.tags, Some(TagsArg::None)) && !to_stdout).then(|| Tags::from_song(&info));
    let scratch = to_stdout.then(ScratchDir::new).transpose()?;
    let target = scratch
        .as_ref()
        .map_or(output.clone(), |s| s.0.join("out.wav"));
    let export = ExportJob {
        pcm: &pcm,
        input_path: Some(&r.input),
        output: &target,
        settings,
        format,
        dither,
        tags,
        overwrite: r.overwrite || to_stdout,
    };
    let human = !g.json
        && match g.progress {
            Progress::Always => true,
            Progress::Auto => std::io::stderr().is_terminal(),
            Progress::Never => false,
        };
    let file = r.input.display().to_string();
    let mut last = -1i64;
    let done = slowdown_render::export(&export, &INTERRUPTED, &mut |pr: RenderProgress| {
        let pct = (pr.fraction() * 1000.0).floor() / 10.0;
        if (pct as i64) != last {
            last = pct as i64;
            events.progress(&file, pct);
            if human {
                eprint!("\rrendering {pct:5.1}%");
            }
        }
    })?;
    if human {
        eprintln!();
    }
    if INTERRUPTED.load(Ordering::Relaxed) {
        // Interrupted right at the end: leave no output behind.
        if !to_stdout {
            let _ = std::fs::remove_file(&done.path);
        }
        return Err(CliError::Render(slowdown_render::RenderError::Cancelled));
    }
    events.progress(&file, 100.0);
    let secs = done.frames as f64 / pcm.sample_rate() as f64;
    if let Some(s) = &scratch {
        stream_wav(&s.0.join("out.wav"))?;
    }
    let shown = if to_stdout {
        "-".to_string()
    } else {
        done.path.display().to_string()
    };
    events.emit(&json!({"event": "done", "file": file, "output": shown, "duration_s": secs}));
    Ok(Exit::Success)
}

/// `--save`: write the effective settings of this run to the session.
fn save_session(
    sctx: Option<&SessionCtx>,
    eff: &slowdown_config::Settings,
    bypass: bool,
    pr: &practice::Practice,
    info: &slowdown_engine::SongInfo,
    duration: Time,
) -> Result<(), CliError> {
    // --no-session (or a missing song): nothing to write.
    let Some(c) = sctx else { return Ok(()) };
    let mut s = c.session.clone();
    sess::record(&mut s, eff, bypass, pr);
    s.media.title = info.title.clone().or(s.media.title);
    s.media.duration_s = Some(duration.secs());
    s.media.sample_rate = Some(info.sample_rate);
    c.save(&s)
}

/// Flags that are parsed but cannot do anything yet are refused, never ignored.
fn reject_unsupported(r: &RenderArgs) -> Result<(), CliError> {
    let no = |what: &str| CliError::Usage(format!("{what} is not supported yet"));
    if r.rate.is_some() {
        return Err(no("--rate (resampling)"));
    }
    if r.input_type.is_some() || r.input == Path::new("-") {
        return Err(no("reading the input from stdin or --input-type"));
    }
    Ok(())
}

/// `--range A-B` / `A..B` / `--from` / `--to`, parsed but not yet resolved.
fn range_refs(p: &crate::args::Processing) -> Result<(Option<TimeRef>, Option<TimeRef>), CliError> {
    let parse = |s: &str| TimeRef::parse(s).map_err(|e| CliError::Usage(e.to_string()));
    let (from, to) = match &p.range {
        Some(r) => {
            let (a, b) = split_range(r)?;
            (Some(a.to_string()), Some(b.to_string()))
        }
        None => (p.from.clone(), p.to.clone()),
    };
    Ok((
        from.as_deref().map(parse).transpose()?,
        to.as_deref().map(parse).transpose()?,
    ))
}

/// `A..B` splits anywhere; `A-B` only between plain times (so `end-2` stays one time).
pub(crate) fn split_range(s: &str) -> Result<(&str, &str), CliError> {
    let plain = |t: &str| matches!(TimeRef::parse(t), Ok(TimeRef::Seconds(_)));
    if let Some((a, b)) = s.split_once("..") {
        return Ok((a.trim(), b.trim()));
    }
    s.match_indices('-')
        .map(|(i, _)| (s[..i].trim(), s[i + 1..].trim()))
        .find(|(a, b)| plain(a) && plain(b))
        .ok_or_else(|| {
            CliError::Usage(format!(
                "bad range {s:?}: use A-B with plain times, or A..B"
            ))
        })
}

fn resolve_range(
    (from, to): (Option<TimeRef>, Option<TimeRef>),
    ctx: &Ctx,
    warn: bool,
) -> Result<Option<(Time, Option<Time>)>, CliError> {
    let resolve = |t: &TimeRef| {
        let c = t.resolve(ctx).map_err(|e| CliError::Usage(e.to_string()))?;
        if let (true, Some(w)) = (warn, &c.warning) {
            eprintln!("slowdown: warning: {w}");
        }
        Ok::<_, CliError>(c.value)
    };
    let (from, to) = (
        from.as_ref().map(resolve).transpose()?,
        to.as_ref().map(resolve).transpose()?,
    );
    if from.is_none() && to.is_none() {
        return Ok(None);
    }
    let duration = ctx.duration;
    let start = from.unwrap_or(Time::ZERO);
    if to.unwrap_or(duration).secs() <= start.secs() {
        return Err(CliError::Usage(format!(
            "the range is empty (start {start}, end {}, song length {duration})",
            to.unwrap_or(duration)
        )));
    }
    Ok(Some((start, to)))
}

fn parse_dither(s: Option<&str>) -> Result<Dither, CliError> {
    match s {
        None | Some("tpdf") => Ok(Dither::Tpdf),
        Some("none") => Ok(Dither::None),
        Some(o) => Err(CliError::Usage(format!(
            "unknown dither {o:?}: use tpdf or none"
        ))),
    }
}

fn pick_format(
    kind: Option<OutType>,
    bits: Option<&str>,
    out: Option<&Path>,
    to_stdout: bool,
    out_is_dir: bool,
) -> Result<Format, CliError> {
    let flac = match (kind, out) {
        (Some(k), _) => matches!(k, OutType::Flac),
        (None, Some(o)) if !to_stdout && !out_is_dir => {
            let f = Format::from_path(o)?;
            matches!(f, Format::Flac16 | Format::Flac24)
        }
        _ => false,
    };
    match (flac, bits.unwrap_or("16")) {
        (false, "16") => Ok(Format::Wav16),
        (false, "24") => Ok(Format::Wav24),
        (false, "32f") => Ok(Format::Wav32f),
        (true, "16") => Ok(Format::Flac16),
        (true, "24") => Ok(Format::Flac24),
        (true, "32f") => Err(CliError::Usage(
            "FLAC cannot hold 32-bit float; use --bits 16 or 24".into(),
        )),
        (_, b) => Err(CliError::Usage(format!(
            "unknown sample format {b:?}: use 16, 24 or 32f"
        ))),
    }
}

/// SPEC-CLI-010 AC3: audio on `-o -` never goes to a terminal.
fn refuse_terminal(to_stdout: bool, stdout_is_terminal: bool) -> Result<(), CliError> {
    if to_stdout && stdout_is_terminal {
        return Err(CliError::Usage(
            "refusing to write audio to a terminal; redirect stdout or use -o FILE".into(),
        ));
    }
    Ok(())
}

fn dry_run(
    g: &Global,
    r: &RenderArgs,
    s: &Settings,
    format: Format,
    dither: Dither,
    output: &Path,
) -> Result<Exit, CliError> {
    let range = s
        .loop_export
        .map(|x| (x.region.a().secs(), Some(x.region.b().secs())))
        .or(s.range.map(|(a, b)| (a.secs(), b.map(Time::secs))));
    let doc = json!({
        "schema": 1, "input": r.input, "output": output,
        "speed_percent": s.effective_speed().percent(), "pitch_cents": s.effective_pitch().total_cents(),
        "quality": s.quality.name(), "bypass": s.bypass, "offline_stretch": s.offline_stretch,
        "format": format!("{format:?}"), "dither": format!("{dither:?}"),
        "range": range.map(|(a, b)| json!({"from": a, "to": b})),
    });
    let text = if g.json {
        doc.to_string() + "\n"
    } else {
        format!(
            "input:   {}\noutput:  {}\nspeed:   {:.1}%\npitch:   {} cents\nquality: {}\nstretch: {}\nformat:  {format:?}\ndither:  {dither:?}\nrange:   {}\n",
            r.input.display(),
            output.display(),
            s.effective_speed().percent(),
            s.effective_pitch().total_cents(),
            s.quality.name(),
            if s.offline_stretch {
                "offline"
            } else {
                "real-time"
            },
            range.map_or("whole song".into(), |(a, b)| format!(
                "{a:.3} s to {}",
                b.map_or("end".into(), |b| format!("{b:.3} s"))
            )),
        )
    };
    crate::write_stdout(&text)?;
    Ok(Exit::Success)
}

/// NDJSON events (schema 1) on stdout, or on stderr when audio uses stdout.
struct Events {
    json: bool,
    stderr: bool,
    progress: bool,
}

impl Events {
    fn emit(&self, v: &serde_json::Value) {
        if !self.json {
            return;
        }
        let mut v = v.clone();
        v["schema"] = 1.into();
        let line = format!("{v}\n");
        let _ = if self.stderr {
            std::io::stderr().write_all(line.as_bytes())
        } else {
            std::io::stdout().write_all(line.as_bytes())
        };
    }

    fn progress(&self, file: &str, pct: f64) {
        if self.progress {
            self.emit(&json!({"event": "progress", "file": file, "pct": pct}));
        }
    }
}

/// A private temp directory for the WAV that is streamed to stdout; removed on drop.
struct ScratchDir(PathBuf);

impl ScratchDir {
    fn new() -> Result<Self, CliError> {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let dir = std::env::temp_dir().join(format!("slowdown-{}-{nanos}", std::process::id()));
        std::fs::create_dir(&dir).map_err(slowdown_render::RenderError::Io)?;
        Ok(ScratchDir(dir))
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The song length: the container's figure, else wait for the decode to end.
fn known_duration(
    info: &slowdown_engine::SongInfo,
    job: &slowdown_engine::DecodeJob,
) -> Result<f64, CliError> {
    if let Some(d) = info.duration_secs() {
        return Ok(d);
    }
    while !job.is_finished() {
        if INTERRUPTED.load(Ordering::Relaxed) {
            job.cancel();
            return Err(CliError::Render(slowdown_render::RenderError::Cancelled));
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Ok(job.pcm().duration_secs())
}

/// Copies a finished WAV to stdout in 64 KiB chunks with the size fields set to
/// 0xFFFFFFFF (a stream). Ctrl-C between chunks stops with 130; a closed pipe is an
/// output error (5).
fn stream_wav(path: &Path) -> Result<(), CliError> {
    use std::io::Read;
    let io = |e| CliError::Render(slowdown_render::RenderError::Io(e));
    let mut f = std::fs::File::open(path).map_err(io)?;
    let mut out = std::io::stdout().lock();
    let mut buf = vec![0u8; 64 * 1024];
    let mut first = true;
    loop {
        if INTERRUPTED.load(Ordering::Relaxed) {
            return Err(CliError::Render(slowdown_render::RenderError::Cancelled));
        }
        let n = f.read(&mut buf).map_err(io)?;
        if n == 0 {
            break;
        }
        if first {
            // The RIFF, fmt and data headers sit inside the first chunk.
            patch_header(&mut buf[..n]);
            first = false;
        }
        out.write_all(&buf[..n]).map_err(io)?;
    }
    out.flush().map_err(io)
}

fn patch_header(b: &mut [u8]) {
    if b.len() < 12 {
        return;
    }
    b[4..8].fill(0xFF);
    let mut at = 12;
    while at + 8 <= b.len() {
        let size = u32::from_le_bytes([b[at + 4], b[at + 5], b[at + 6], b[at + 7]]) as usize;
        if &b[at..at + 4] == b"data" {
            b[at + 4..at + 8].fill(0xFF);
            return;
        }
        at += 8 + size + (size & 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A test cannot give the binary a real terminal, so the decision is tested directly;
    /// the pipe case is covered by `render_to_stdout_is_a_wav_stream` in `tests/cli.rs`.
    #[test]
    fn spec_cli_010_ac3_audio_is_refused_on_a_terminal_with_exit_2() {
        let e = refuse_terminal(true, true).expect_err("refused");
        assert_eq!(e.exit(), Exit::Usage);
        assert!(e.to_string().contains("terminal"), "{e}");
        assert!(refuse_terminal(true, false).is_ok(), "a pipe is fine");
        assert!(refuse_terminal(false, true).is_ok(), "no -o - is fine");
    }
}
