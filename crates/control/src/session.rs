// SPDX-License-Identifier: GPL-3.0-or-later
//! Session <-> engine wiring shared by both frontends: where a song's session is saved
//! (SPEC-SESS-001), what the engine echoes back into the view, restore on open
//! (SPEC-SESS-020), the sync into the session and the autosave (SPEC-SESS-021).

use std::path::{Path, PathBuf};

use lento_engine::{Command, Engine, EngineWarning, Event, PlayState};
use lento_session::{Autosave, Lookup, Session, Status, Store};
use lento_types::{Pitch, Quality, Speed, Time};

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

    /// Deletes the stored session (`session reset --all`). Returns whether one existed.
    pub fn delete(&self) -> Result<bool, String> {
        let err = |e: &dyn std::fmt::Display| format!("cannot delete the session: {e}");
        match &self.target {
            Target::Song { store, key, .. } | Target::Key { store, key } => {
                store.delete(key).map_err(|e| err(&e))
            }
            Target::File(path) => match std::fs::remove_file(path) {
                Ok(()) => Ok(true),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
                Err(e) => Err(err(&e)),
            },
        }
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
        // The engine refused the stems (format mismatch, or a load in progress): no mixer.
        Event::Warning(EngineWarning::Rejected {
            command: "load-stems",
            ..
        }) => {
            view.aux.stems = None;
            view.msg = tr!("msg-stems-could-not-be-loaded");
        }
        Event::Warning(EngineWarning::Rejected { .. }) => {}
        Event::Warning(w) => view.msg = format!("{w:?}"), // engine debug text, English
        Event::SongEnded => view.aux.nav.on_song_ended(),
        Event::DeviceLost => view.msg = tr!("msg-audio-device-lost"),
        _ => {}
    }
}

/// Whether the engine answers `c` with one [`Event::ParamsChanged`].
fn echoes_params(c: &Command) -> bool {
    matches!(
        c,
        Command::SetSpeed(_)
            | Command::SetPitch { .. }
            | Command::SetVolume(_)
            | Command::SetQuality(_)
            | Command::SetBypass(_)
            | Command::SetEq {
                band: 0..lento_engine::EQ_BANDS,
                ..
            }
            | Command::SetEqBands { .. }
            | Command::SetEqPreamp(_)
            | Command::SetEqBypass(_)
            | Command::SetChannelMode(_)
            | Command::SetBalance(_)
            | Command::SetMonoProcessing(_)
            | Command::SetLimiter(_)
            | Command::SetFormant(_)
            | Command::SetRewindOnStop(_)
            | Command::SetStartDelay(_)
    )
}

/// Sends `c`, counting its params echo in `pending_params` like a key press does. An uncounted
/// echo (restore's formant, rewind and start delay) would otherwise use up the count of a
/// speed key pressed meanwhile, and the stale params it carries would undo that key.
pub fn send_counted(engine: &Engine, view: &mut View, c: Command) {
    if echoes_params(&c) {
        view.aux.pending_params += 1;
    }
    engine.send(c);
}

/// Hands loaded stems to the engine and starts the mixer with the session's mix (the one route
/// for cached stems at open and for a split that just finished).
pub fn load_stems(
    engine: &Engine,
    view: &mut View,
    tracks: lento_engine::StemTracks,
    names: Vec<String>,
    model: &str,
) {
    engine.send(Command::LoadStems(tracks));
    for c in view.stems_loaded(names, model) {
        engine.send(c);
    }
}

/// Restores the loop, the grid and the playhead from the session (SPEC-SESS-020), through
/// `Session::restore` so the GUI restores the same state. `--start` wins over the stored
/// position.
pub fn restore(engine: &Engine, view: &mut View, init: &Init) {
    let r = view.session.restore(view.duration);
    if !r.warnings.is_empty() {
        view.msg = tr!("msg-session-warnings", "w" => r.warnings.join("; "));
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
    // Cached stems (SPEC-DSP-041): play them, with the session's mix.
    if let Some((stems, model)) = view.aux.stems_offer.take() {
        match stems.tracks() {
            Ok(t) => load_stems(engine, view, t, stems.names(), &model),
            Err(e) => view.msg = e,
        }
    }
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
    for c in view.practice_commands() {
        send_counted(engine, view, c);
    }
    // The engine keeps the last song's values: these two belong to this song.
    let c = view.rewind_command();
    send_counted(engine, view, c);
    send_counted(
        engine,
        view,
        Command::SetFormant(view.session.playback.formant),
    );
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
            view.msg = tr!("msg-trainer-needs-a-loop-set-a");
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
                view.msg = tr!("msg-session-not-saved", "e" => e);
            }
        }
    }
}

/// The result of looking a song up in the store (SPEC-SESS-001, SPEC-SESS-023).
#[derive(Debug)]
pub enum Opened {
    /// Found or fresh: use this one.
    Ready(Box<SessionCtx>),
    /// The file changed since an older session was saved ("Is this the same song?"): `yes`
    /// reuses and moves the old session on the next save, `no` starts a fresh one.
    Relink {
        yes: Box<SessionCtx>,
        no: Box<SessionCtx>,
    },
}

/// Opens the session of `song` read-only (nothing is moved or renamed until the first `save`).
/// A store that cannot be read is an error. Runs file I/O: keep it off the UI thread.
pub fn open_song(store: &Store, song: &Path) -> Result<Opened, String> {
    let e = |e: lento_session::SessionError| format!("session: {e}");
    let mk = |key: String, from: Option<&str>, relink: Option<(String, String)>| {
        let (session, existed, corrupt, warn) = match from {
            Some(k) => {
                let o = store.peek(k).map_err(e)?;
                let bad = o.status == Status::Corrupt;
                let w = bad.then(|| "the session file is unreadable; it is ignored".to_string());
                (o.session, !bad && o.status != Status::Fresh, bad, w)
            }
            None => (Session::default(), false, false, None),
        };
        let target = Target::Song {
            store: store.clone(),
            song: song.to_path_buf(),
            key,
        };
        let warnings = warn.into_iter().collect();
        Ok::<_, String>(SessionCtx::new(
            target, session, existed, warnings, relink, corrupt,
        ))
    };
    match store.lookup(song).map_err(e)? {
        Lookup::Found { key } => Ok(Opened::Ready(Box::new(mk(key.clone(), Some(&key), None)?))),
        Lookup::Fresh { key } => Ok(Opened::Ready(Box::new(mk(key, None, None)?))),
        Lookup::RelinkCandidate { key, old_key } => Ok(Opened::Relink {
            yes: Box::new(mk(
                key.clone(),
                Some(&old_key),
                Some((old_key.clone(), key.clone())),
            )?),
            no: Box::new(mk(key, None, None)?),
        }),
    }
}

/// A view for a song about to load, with the speed and pitch the engine has now.
pub fn new_view(session: Session, speed: Speed, pitch: Pitch) -> View {
    View {
        state: PlayState::Empty,
        pos: 0.0,
        duration: 0.0,
        speed,
        pitch,
        a: None,
        b: None,
        region: None,
        looping: false,
        session,
        msg: String::new(),
        aux: crate::Aux::default(),
    }
}

/// The commands that put the session's speed, pitch and quality on the engine; the view gets
/// them too (the engine starts a song with whatever it had; `restore` handles the rest).
pub fn param_commands(view: &mut View) -> Vec<Command> {
    let p = &view.session.playback;
    let speed = Speed::from_ratio(p.speed).value;
    let cents = p
        .pitch_semitones
        .saturating_mul(100)
        .saturating_add(p.cents);
    let pitch = Pitch::from_cents(cents).value;
    let quality = p
        .stretch_quality
        .as_deref()
        .and_then(|n| Quality::ALL.into_iter().find(|q| q.name() == n));
    let mut v = vec![
        Command::SetSpeed(speed.ratio()),
        Command::SetPitch {
            semitones: pitch.semitones(),
            cents: pitch.cents(),
        },
    ];
    v.extend(quality.map(Command::SetQuality));
    v.extend(view.mix_commands()); // EQ, balance, channels, volume, bypass (M4-12)
    (view.speed, view.pitch) = (speed, pitch);
    v
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn song(dir: &Path, byte: u8) -> PathBuf {
        let p = dir.join("a.bin");
        std::fs::write(&p, vec![byte; 4096]).unwrap();
        p
    }

    #[test]
    fn fresh_then_saved_then_found() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::new(d.path().join("s"));
        let f = song(d.path(), 1);
        let Opened::Ready(c) = open_song(&store, &f).unwrap() else {
            panic!("fresh is ready");
        };
        assert!(!c.existed);
        let mut s = c.session.clone();
        s.playback.speed = 0.7;
        c.save(&s).unwrap();
        let Opened::Ready(c) = open_song(&store, &f).unwrap() else {
            panic!("found is ready");
        };
        assert!(c.existed);
        assert_eq!(c.session.playback.speed, 0.7);
        let mut v = new_view(c.session, Speed::default(), Pitch::default());
        let cmds = param_commands(&mut v);
        assert!(matches!(cmds[0], Command::SetSpeed(r) if (r - 0.7).abs() < 1e-9));
        assert!((v.speed.ratio() - 0.7).abs() < 1e-9);
    }

    #[test]
    fn a_changed_file_offers_relink_and_yes_moves_the_session() {
        let d = tempfile::tempdir().unwrap();
        let store = Store::new(d.path().join("s"));
        let f = song(d.path(), 1);
        let Opened::Ready(c) = open_song(&store, &f).unwrap() else {
            panic!()
        };
        let mut s = c.session.clone();
        s.playback.speed = 0.6;
        c.save(&s).unwrap();
        song(d.path(), 2); // same path, new content
        let Opened::Relink { yes, no } = open_song(&store, &f).unwrap() else {
            panic!("relink candidate");
        };
        assert!(!no.existed);
        assert_eq!(yes.session.playback.speed, 0.6);
        yes.save(&yes.session).unwrap();
        let Opened::Ready(c) = open_song(&store, &f).unwrap() else {
            panic!("found after relink");
        };
        assert_eq!(c.session.playback.speed, 0.6);
    }
}
