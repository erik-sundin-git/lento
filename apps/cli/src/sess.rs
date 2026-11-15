// SPDX-License-Identifier: GPL-3.0-or-later
//! Session glue for the CLI: find the session of a song (SPEC-SESS-001), turn it into a
//! config layer (SPEC-CLI-004 AC1) and write the effective settings back (`--save`).

use std::path::{Path, PathBuf};

use slowdown_config::{Config, Layer, Settings};
pub use slowdown_control::session::SessionCtx;
use slowdown_control::session::Target;
use slowdown_session::{Lookup, Session, Status, Store};
use slowdown_types::{Pitch, Quality, Speed};

use crate::args::Global;
use crate::exit::CliError;
use crate::practice::{Practice, unit_name};

fn other(e: impl std::fmt::Display) -> CliError {
    CliError::Other(format!("session: {e}"))
}

fn is_key(v: &str) -> bool {
    v.len() >= 2
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// `None` with `--no-session` (the store is never touched) or when `song` is not a file.
/// Opening is read-only (`Store::peek`); a relink and a corrupt-file rename wait for `save`.
pub fn open(g: &Global, cfg: &Config, song: &Path) -> Result<Option<SessionCtx>, CliError> {
    if g.no_session {
        return Ok(None);
    }
    let store = Store::new(cfg.session_dir.clone());
    let mut warnings = Vec::new();
    let mut relink = None;
    let (target, session, existed, corrupt) = match g.session.as_deref() {
        Some(v) if is_key(v) && !Path::new(v).exists() => {
            let o = store.peek(v).map_err(other)?;
            let existed = !matches!(o.status, Status::Fresh | Status::Corrupt);
            recovered(&o.status, &mut warnings);
            let key = v.to_string();
            (
                Target::Key { store, key },
                o.session,
                existed,
                o.status == Status::Corrupt,
            )
        }
        Some(v) => {
            let path = PathBuf::from(v);
            let found = path.exists();
            let s = if found {
                let text = std::fs::read_to_string(&path).map_err(other)?;
                serde_json::from_str(&text).map_err(other)?
            } else {
                Session::default()
            };
            (Target::File(path), s, found, false)
        }
        None => {
            if !song.is_file() {
                return Ok(None);
            }
            let (key, open_key) = match store.lookup(song).map_err(other)? {
                Lookup::Found { key } => (key.clone(), Some(key)),
                Lookup::Fresh { key } => (key, None),
                Lookup::RelinkCandidate { key, old_key } if g.relink => {
                    relink = Some((old_key.clone(), key.clone()));
                    (key, Some(old_key))
                }
                Lookup::RelinkCandidate { key, .. } => {
                    warnings.push(format!(
                        "{} changed since its session was saved; an older session exists. \
                             Pass --relink to reuse it",
                        song.display()
                    ));
                    (key, None)
                }
            };
            let o = open_key
                .map(|k| store.peek(&k).map_err(other))
                .transpose()?;
            let (session, existed, corrupt) = match o {
                Some(o) => {
                    recovered(&o.status, &mut warnings);
                    let bad = o.status == Status::Corrupt;
                    (o.session, !bad, bad)
                }
                None => (Session::default(), false, false),
            };
            let song = song.to_path_buf();
            (Target::Song { store, song, key }, session, existed, corrupt)
        }
    };
    Ok(Some(SessionCtx::new(
        target, session, existed, warnings, relink, corrupt,
    )))
}

/// The session as a precedence layer (below env and flags, above the config file).
pub fn layer(c: &SessionCtx) -> Option<Layer> {
    if !c.existed {
        return None;
    }
    let p = &c.session.playback;
    let cents = p
        .pitch_semitones
        .saturating_mul(100)
        .saturating_add(p.cents);
    Some(Layer {
        speed: Some(Speed::from_ratio(p.speed).value),
        pitch: Some(Pitch::from_cents(cents).value),
        quality: p
            .stretch_quality
            .as_deref()
            .and_then(|n| Quality::ALL.into_iter().find(|q| q.name() == n)),
        device: None,
    })
}

fn recovered(status: &Status, warnings: &mut Vec<String>) {
    if *status == Status::Corrupt {
        warnings.push(
            "the session file is unreadable; it is ignored and set aside if the session is saved"
                .into(),
        );
    }
}

/// Writes the effective settings into `s` (`--save`): speed, pitch, quality, bypass, the
/// tempo grid with its snap setting, pre-roll, gap, count-in and the loop of this run.
pub fn record(s: &mut Session, eff: &Settings, bypass: bool, pr: &Practice) {
    s.playback.speed = eff.speed.value.ratio();
    s.playback.pitch_semitones = eff.pitch.value.semitones();
    s.playback.cents = eff.pitch.value.cents();
    s.playback.stretch_quality = Some(eff.quality.value.name().to_string());
    s.playback.bypass = bypass;
    record_practice(s, pr);
}

/// The tempo grid, pre-roll, gap, count-in and loop part of `record`.
pub fn record_practice(s: &mut Session, pr: &Practice) {
    if let Some(g) = &pr.grid {
        s.set_tempo_grid(&g.grid, g.snap.is_some());
        if let (Some(t), Some(u)) = (s.tempo.as_mut(), g.snap) {
            t.snap_unit = Some(unit_name(u).into());
        }
    }
    s.practice.pre_roll_s = pr.pre_roll_s;
    s.practice.set_gap(pr.gap_s, pr.gap_beats);
    s.practice.count_in_beats = pr.count_in;
    s.practice.every_pass = pr.every_pass;
    if let Some(l) = &pr.loop_ {
        let mut t = s.temp_loop.take().unwrap_or_default();
        t.a = l.region.a().secs();
        t.b = l.region.b().secs();
        t.pre_roll_s = pr.pre_roll_s;
        t.beat_timed = l.beat_timed;
        t.enabled = true;
        if t.id.is_empty() {
            t.id = "temp".into();
        }
        s.temp_loop = Some(t);
    }
}

/// Saves the session; a failure is an output error (exit 8 family).
pub fn save(c: &SessionCtx, s: &Session) -> Result<(), CliError> {
    c.save(s).map_err(CliError::Output)
}
