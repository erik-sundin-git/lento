// SPDX-License-Identifier: GPL-3.0-or-later
//! Session glue for the CLI: find the session of a song (SPEC-SESS-001), turn it into a
//! config layer (SPEC-CLI-004 AC1) and write the effective settings back (`--save`).

use std::path::{Path, PathBuf};

use slowdown_config::{Config, Layer, Settings};
use slowdown_session::{Lookup, Session, Status, Store};
use slowdown_types::{Pitch, Quality, Speed};

use crate::args::Global;
use crate::exit::CliError;
use crate::practice::{Practice, unit_name};

enum Target {
    /// The song's own session, found by content key.
    Song {
        store: Store,
        song: PathBuf,
        key: String,
    },
    /// `--session KEY`: a store key, no song identity.
    Key { store: Store, key: String },
    /// `--session PATH`: a session file.
    File(PathBuf),
}

pub struct SessionCtx {
    target: Target,
    pub session: Session,
    /// A session was found on disk (a fresh default does not take part in precedence).
    pub existed: bool,
    pub warnings: Vec<String>,
}

fn other(e: impl std::fmt::Display) -> CliError {
    CliError::Other(format!("session: {e}"))
}

fn is_key(v: &str) -> bool {
    v.len() >= 2
        && v.chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

impl SessionCtx {
    /// `None` with `--no-session` (the store is never touched) or when `song` is not a file.
    /// With `dry` nothing is written, not even a relink.
    pub fn open(
        g: &Global,
        cfg: &Config,
        song: &Path,
        dry: bool,
    ) -> Result<Option<Self>, CliError> {
        if g.no_session {
            return Ok(None);
        }
        let store = Store::new(cfg.session_dir.clone());
        let mut warnings = Vec::new();
        let (target, session, existed) = match g.session.as_deref() {
            Some(v) if is_key(v) && !Path::new(v).exists() => {
                let o = store.open(v).map_err(other)?;
                let existed = !matches!(o.status, Status::Fresh | Status::Recovered(_));
                recovered(&o.status, &mut warnings);
                let key = v.to_string();
                (Target::Key { store, key }, o.session, existed)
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
                (Target::File(path), s, found)
            }
            None => {
                if !song.is_file() {
                    return Ok(None);
                }
                let (key, open_key) = match store.lookup(song).map_err(other)? {
                    Lookup::Found { key } => (key.clone(), Some(key)),
                    Lookup::Fresh { key } => (key, None),
                    Lookup::RelinkCandidate { key, old_key } if g.relink => {
                        if !dry {
                            store.relink(song, &old_key, &key).map_err(other)?;
                        }
                        let k = if dry { old_key } else { key.clone() };
                        (key, Some(k))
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
                    .map(|k| store.open(&k).map_err(other))
                    .transpose()?;
                let (session, existed) = match o {
                    Some(o) => {
                        recovered(&o.status, &mut warnings);
                        (o.session, !matches!(o.status, Status::Recovered(_)))
                    }
                    None => (Session::default(), false),
                };
                let song = song.to_path_buf();
                (Target::Song { store, song, key }, session, existed)
            }
        };
        Ok(Some(SessionCtx {
            target,
            session,
            existed,
            warnings,
        }))
    }

    /// The session as a precedence layer (below env and flags, above the config file).
    pub fn layer(&self) -> Option<Layer> {
        if !self.existed {
            return None;
        }
        let p = &self.session.playback;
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

    pub fn save(&self, s: &Session) -> Result<(), CliError> {
        match &self.target {
            Target::Song { store, song, key } => {
                store.save_for(song, key, s).map_err(other)?;
                let _ = store.touch_recent(song, s.media.title.as_deref());
                Ok(())
            }
            Target::Key { store, key } => store.save(key, s).map_err(other),
            Target::File(path) => {
                let tmp = path.with_extension("json.tmp");
                let text = serde_json::to_string_pretty(s).map_err(other)?;
                if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
                    std::fs::create_dir_all(dir).map_err(other)?;
                }
                std::fs::write(&tmp, text).map_err(other)?;
                std::fs::rename(&tmp, path).map_err(other)
            }
        }
    }
}

fn recovered(status: &Status, warnings: &mut Vec<String>) {
    if let Status::Recovered(p) = status {
        warnings.push(format!(
            "the session file was unreadable; moved to {} and starting fresh",
            p.display()
        ));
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
            t.extra.insert("snap_unit".into(), unit_name(u).into());
        }
    }
    s.practice.pre_roll_s = pr.pre_roll_s;
    s.practice.gap_s = pr.gap_s;
    s.practice.count_in_beats = pr.count_in;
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
