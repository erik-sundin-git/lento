// SPDX-License-Identifier: GPL-3.0-or-later
//! Session <-> engine wiring shared by both frontends: where a song's session is saved
//! (SPEC-SESS-001), what the engine echoes back into the view, restore on open
//! (SPEC-SESS-020), the sync into the session and the autosave (SPEC-SESS-021).

use std::path::PathBuf;

use slowdown_engine::{Command, Engine, EngineWarning, Event};
use slowdown_session::{Autosave, Session, Store};
use slowdown_types::Time;

use crate::View;

/// Where a session is saved.
#[derive(Debug)]
pub enum Target {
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

#[derive(Debug)]
pub struct SessionCtx {
    pub target: Target,
    pub session: Session,
    /// A session was found on disk (a fresh default does not take part in precedence).
    pub existed: bool,
    pub warnings: Vec<String>,
    /// `--relink`: (old key, new key), moved by `save` only.
    pub relink: Option<(String, String)>,
    /// The file on disk is unparsable; `save` sets it aside first.
    pub corrupt: bool,
}

impl SessionCtx {
    pub fn new(
        target: Target,
        session: Session,
        existed: bool,
        warnings: Vec<String>,
        relink: Option<(String, String)>,
        corrupt: bool,
    ) -> Self {
        Self {
            target,
            session,
            existed,
            warnings,
            relink,
            corrupt,
        }
    }

    pub fn save(&self, s: &Session) -> Result<(), String> {
        self.write(s)
            .map_err(|e| format!("cannot write the session: {e}"))
    }

    fn write(&self, s: &Session) -> Result<(), String> {
        match &self.target {
            Target::Song { store, song, key } => {
                if self.corrupt {
                    store.open(key).map_err(|e| e.to_string())?; // sets the bad file aside
                }
                if let Some((old, new)) = &self.relink {
                    store.relink(song, old, new).map_err(|e| e.to_string())?;
                }
                store.save_for(song, key, s).map_err(|e| e.to_string())?;
                let _ = store.touch_recent(song, s.media.title.as_deref());
                Ok(())
            }
            Target::Key { store, key } => {
                if self.corrupt {
                    store.open(key).map_err(|e| e.to_string())?;
                }
                store.save(key, s).map_err(|e| e.to_string())
            }
            Target::File(path) => {
                let tmp = path.with_extension("json.tmp");
                let text = serde_json::to_string_pretty(s).map_err(|e| e.to_string())?;
                if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
                    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                }
                std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
                std::fs::rename(&tmp, path).map_err(|e| e.to_string())
            }
        }
    }
}

/// How the run starts (after the song is loaded).
#[derive(Debug)]
pub struct Init {
    pub path: std::path::PathBuf,
    pub start: Option<f64>,
    pub paused: bool,
    pub flags: crate::train::Flags,
    /// `--loop @name`: the saved loop to recall on open.
    pub loop_name: Option<String>,
    /// `[gui] playhead_offset_ms`: the manual output offset (`SPEC-PLAY-012` AC2).
    pub offset_ms: i32,
}

/// Applies the engine's own view of speed, pitch and loop, so what is saved is what the engine
/// has even after a clamp or a rejected command.
pub fn apply(ev: Event, view: &mut View) {
    match ev {
        // Every speed or pitch command is echoed once; only the echo of the last one is
        // current, an earlier one would undo a key press that is still in flight.
        Event::ParamsChanged(p) => {
            view.aux.pending_params = view.aux.pending_params.saturating_sub(1);
            view.aux.dirty = true;
            if view.aux.pending_params == 0 {
                (view.speed, view.pitch) = (p.speed, p.pitch);
            }
        }
        Event::LoopChanged(l) if !view.loop_echo_is_current(l.region, l.enabled) => {}
        Event::LoopChanged(l) => {
            view.aux.dirty = true;
            // Echoes arrive in command order (a grid echo carries no region yet), so A and B
            // follow the last one. A lone A or B (no loop yet) lives only here: an echo
            // without a region keeps it.
            match l.region {
                Some(r) => (view.a, view.b) = (Some(r.a().secs()), Some(r.b().secs())),
                None if view.region.is_some() => (view.a, view.b) = (None, None),
                None => {}
            }
            (view.region, view.looping) = (l.region, l.enabled);
        }
        Event::Trainer(p) => {
            view.aux.dirty = true;
            view.aux.pr.progress = Some(p);
        }
        Event::Warning(EngineWarning::Rejected { .. }) => {}
        Event::Warning(w) => view.msg = format!("{w:?}"),
        Event::DeviceLost => view.msg = "audio device lost".into(),
        _ => {}
    }
}

/// Restores the loop, the grid and the playhead from the session (SPEC-SESS-020), through
/// `Session::restore` so the GUI restores the same state. `--start` wins over the stored
/// position.
pub fn restore(engine: &Engine, view: &mut View, init: &Init) {
    let r = view.session.restore(view.duration);
    if !r.warnings.is_empty() {
        view.msg = format!("session: {}", r.warnings.join("; "));
    }
    if let Some(c) = view.load_grid() {
        engine.send(c);
    }
    if let Some(l) = r.loop_ {
        let cmd = view.set_region(l.region.a().secs(), l.region.b().secs());
        view.looping = l.enabled;
        engine.send(cmd);
        engine.send(Command::SetLooping(l.enabled));
    }
    view.aux.loop_base = Some((view.region, view.looping));
    // Practice settings: the session's, then the flags of this run (SPEC-SESS-020 AC1).
    view.aux.pr = crate::train::Pr {
        sent_grid: view.aux.pr.sent_grid,
        ..crate::train::Pr::from_session(&view.session)
    };
    if let Err(e) = view.apply_flags(&init.flags) {
        view.msg = e;
    }
    if let Some(c) = view.sync_grid() {
        engine.send(c);
    }
    view.practice_commands()
        .into_iter()
        .for_each(|c| engine.send(c));
    if let Some(name) = &init.loop_name {
        view.recall_named(name)
            .into_iter()
            .for_each(|c| engine.send(c));
    }
    if init.flags.trainer {
        if view.region.is_some() {
            view.looping = true;
            engine.send(Command::StartTrainer(view.aux.pr.trainer));
        } else {
            view.msg = "--trainer needs a loop: set A and B first".into();
        }
    }
    let start = init.start.unwrap_or(r.position_s);
    if start > 0.0 {
        engine.send(Command::Seek {
            pos: Time::from_secs(start),
        });
    }
    if !init.paused {
        engine.send(Command::Play);
    }
}

/// Copies what the player owns into the session, except the position. The loop is written
/// only when a key changed it, so a restored loop or a stored temporary loop survives
/// a session in which the player did not touch the loop.
pub fn sync(view: &mut View) {
    let cur = (view.region, view.looping);
    let beat = view.beat_secs();
    let loop_changed = std::mem::take(&mut view.aux.keyed) && view.aux.loop_base != Some(cur);
    let s: &mut Session = &mut view.session;
    s.playback.speed = view.speed.ratio();
    s.playback.pitch_semitones = view.pitch.semitones();
    s.playback.cents = view.pitch.cents();
    view.aux.pr.store(s, beat);
    if loop_changed {
        view.aux.loop_base = Some(cur);
        s.temp_loop = view.region.map(|r| {
            let mut t = s.temp_loop.take().unwrap_or_default();
            (t.a, t.b, t.enabled) = (r.a().secs(), r.b().secs(), view.looping);
            if t.id.is_empty() {
                t.id = "temp".into();
            }
            t
        });
    }
}

/// Syncs, stores the position and saves (no store with `--no-session`).
pub fn save(view: &mut View, sctx: Option<&SessionCtx>) -> Result<(), String> {
    let Some(ctx) = sctx else { return Ok(()) };
    sync(view);
    view.session.position_s = view.pos;
    ctx.save(&view.session)
}

/// The automatic save (SPEC-SESS-021 AC1): a change (`view.aux.dirty`, set where keys and
/// engine echoes are applied) starts the debounce, and the save runs once it is due. A failed
/// save is a message and is retried after `MAX_WAIT_S`.
pub fn autosave_tick(view: &mut View, auto: &mut Autosave, sctx: Option<&SessionCtx>) {
    if sctx.is_none() {
        return;
    }
    if std::mem::take(&mut view.aux.dirty) {
        auto.changed(view.aux.clock);
    }
    if auto.due(view.aux.clock) {
        match save(view, sctx) {
            Ok(()) => auto.saved(),
            Err(e) => {
                auto.failed(view.aux.clock);
                view.msg = format!("session not saved: {e}");
            }
        }
    }
}
