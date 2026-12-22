// SPDX-License-Identifier: GPL-3.0-or-later
//! The engine bridge: [`Player`], a plain-Rust presenter over `lento_control` (testable without
//! Qt), and `PlayerModel`, the thin QObject QML sees.
//!
//! Threads (architecture.md section 2): everything here runs on the GUI thread. Per tick it
//! reads the engine's lock-free snapshot and drains events with `try_recv`; commands go out
//! with `engine.send`, which never blocks. Slow jobs run on the [`Worker`].

// cxx-qt 0.10 generates a public handler type per `#[qsignal]` without `Debug`; the
// attribute is not allowed on the bridge module itself.
#![allow(missing_debug_implementations)]

use std::path::PathBuf;
use std::time::Instant;

use lento_control::i18n::{now, now_args};
use lento_control::session::{
    Init, SessionCtx, apply, new_view, param_commands, restore, send_counted,
};
use lento_control::{Action, PlayheadEstimator, TrainerDriver, View, plan};
use lento_engine::{Command, Engine, EngineConfig, EngineWarning, Event, PlayState, Receiver};
use lento_session::{Autosave, Session, Store};

use crate::stems::{self, Kind, State as StemsState, StemsSetup};
use crate::tick::{Changed, FrameTick, Shown};
use crate::worker::{Done, Job, SharedCtx, Worker, write_session};

/// Where the player keeps sessions and analyses; `None` turns each off (tests).
#[derive(Debug, Default)]
pub struct Setup {
    pub store: Option<Store>,
    pub analysis_cache: Option<PathBuf>,
    /// Q12: the playlists the sidebar shows (`None`: an empty private set, tests).
    pub lists: Option<crate::files::Shared>,
}

/// The player state behind `PlayerModel`.
#[derive(Debug)]
pub struct Player {
    // First, so it drops first: the jobs are cancelled before the engine goes.
    worker: Worker,
    engine: Engine,
    events: Receiver<Event>,
    view: View,
    head: PlayheadEstimator,
    t0: Instant,
    setup: Setup,
    /// A probed song waiting for `Loaded`, with its session.
    pending: Option<(PathBuf, Option<Box<SessionCtx>>)>,
    /// The loaded song and its session target (Q20: saved by `save`, the autosave and `Drop`).
    song: Option<(PathBuf, Option<SharedCtx>)>,
    /// Q20: the autosave debounce (SPEC-SESS-021).
    auto: Autosave,
    /// Q20: the engine's song counter for the loaded song (what a save's result is matched to).
    song_id: u64,
    /// Q12: a changed file waiting for the "same song?" answer (`yes`, `no` sessions).
    ask: Option<(PathBuf, Box<SessionCtx>, Box<SessionCtx>)>,
    /// Q12: the playlists (shared with `LibraryModel`). The active list's `Nav` is swapped into
    /// `view.aux.nav` while this presenter works (`nav_in`/`nav_out`), so the keys, the end of
    /// a song and a failed open act on the list the sidebar shows.
    lists: crate::files::Shared,
    status: String,
    drive: FrameTick,
    shown: Shown,
    drained: u64,
    driver: TrainerDriver,
    chimes_sent: u32,
    // Q11: the export page's view of the running export (written by `done`, `start_export`).
    export: std::cell::RefCell<crate::export::Report>,
    // Q10: the stems job and panel state, the setup (`None`: stems off), the detected key.
    stems: StemsState,
    stems_setup: Option<StemsSetup>,
    // Q25: the shared 16-bit stems of the loaded split, for the export of the stem mix.
    stem_pcm: Option<lento_render::StemPcm>,
    key: Option<(u8, bool)>,
    /// Q21: the engine's last loop settings echo (crossfade, pre-roll, count-in); tests read it.
    loop_seen: Option<lento_engine::LoopSettings>,
    // Q23: loop undo and redo (Ctrl+Z, Ctrl+Shift+Z).
    undo: lento_control::Undo,
}

impl Player {
    /// `deliver` hands worker results back to the GUI thread, where they go to [`Player::done`].
    pub fn new(
        engine: Engine,
        events: Receiver<Event>,
        setup: Setup,
        deliver: impl Fn(Done) + Send + 'static,
    ) -> Self {
        let now = Instant::now();
        let lists = setup.lists.clone().unwrap_or_default();
        Player {
            lists,
            worker: Worker::new(deliver),
            engine,
            events,
            view: new_view(Session::default(), Default::default(), Default::default()),
            head: PlayheadEstimator::new(now),
            loop_seen: None,
            t0: now,
            setup,
            pending: None,
            song: None,
            auto: Autosave::new(),
            song_id: 0,
            undo: lento_control::Undo::default(), // Q23
            ask: None,
            status: String::new(),
            drive: FrameTick::default(),
            shown: Shown::default(),
            drained: 0,
            driver: TrainerDriver::default(),
            chimes_sent: 0,
            export: Default::default(),
            stems: StemsState::default(),
            stems_setup: None,
            stem_pcm: None,
            key: None,
        }
    }

    /// The system's audio output, else an engine without sound (and a status line saying so).
    /// `LENTO_QT_NO_AUDIO=1` skips the device (tests: no sound from a test run).
    pub fn start_engine() -> Option<(Engine, Receiver<Event>, String)> {
        let cfg = EngineConfig::default();
        if std::env::var_os("LENTO_QT_NO_AUDIO").is_some_and(|v| v == "1") {
            return Engine::new(cfg).ok().map(|(e, r)| (e, r, String::new()));
        }
        match Engine::live(cfg.clone(), None) {
            Ok((e, r)) => Some((e, r, String::new())),
            Err(err) => Engine::new(cfg).ok().map(|(e, r)| {
                (
                    e,
                    r,
                    now_args("app-no-device", &[("error", err.to_string())]),
                )
            }),
        }
    }

    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    /// The player view (loop, grid, session); tests read it.
    pub fn view(&self) -> &View {
        &self.view
    }

    // Q26:
    /// Load the user EQ preset slots `[eq.presets.1..10]` from `c` (egui `apply_config`).
    pub fn load_user_presets(&mut self, c: &lento_config::Config) {
        for (i, slot) in self.view.aux.mix.presets.iter_mut().enumerate() {
            *slot = c
                .eq_preset(&(i + 1).to_string())
                .map(|p| lento_control::mix::UserPreset {
                    name: p.name,
                    bands: p.bands,
                    preamp_db: p.preamp_db,
                });
        }
    }

    /// Save the slots stored since the last call into the config file `path` (written off the
    /// GUI thread; nothing without a path or a stored slot).
    pub fn save_user_presets(&mut self, path: Option<PathBuf>) {
        let stored = self.view.aux.mix.take_stored();
        let Some(path) = path.filter(|_| !stored.is_empty()) else {
            return;
        };
        let edits = stored
            .iter()
            .map(|(n, p)| {
                let bands: Vec<f64> = p.bands.iter().map(|b| f64::from(*b)).collect();
                lento_config::Edit::preset(*n, &p.name, f64::from(p.preamp_db), &bands)
            })
            .collect();
        crate::settings::write_async(path, edits, |_| {});
    }
    // End Q26.

    pub fn shown(&self) -> &Shown {
        &self.shown
    }

    /// Engine events drained so far.
    pub fn drained(&self) -> u64 {
        self.drained
    }

    pub fn set_status(&mut self, s: String) {
        self.status = s;
    }

    /// Opens `path`: probe and session lookup on the worker, then `Load` from [`Player::done`].
    pub fn open(&mut self, path: PathBuf) {
        let store = self.setup.store.clone();
        let ok = self.worker.submit(Job::Open { path, store });
        self.worker_alive(ok);
    }

    /// A worker result, on the GUI thread.
    pub fn done(&mut self, d: Done) {
        match d {
            Done::Opened {
                path,
                result: Ok(ctx),
            } => {
                self.engine.send(Command::Load { path: path.clone() });
                self.pending = Some((path, ctx));
            }
            Done::Opened {
                path,
                result: Err(e),
            } => {
                let name = path.file_name().map_or_else(
                    || path.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                );
                self.status = now_args("files-cannot-open", &[("name", name), ("why", e)]);
                // Q12: the track is greyed; after an auto-advance the next one is requested.
                self.nav_in();
                self.view.aux.nav.failed(&path);
                self.nav_out();
            }
            Done::Relink { path, yes, no } => self.ask = Some((path, yes, no)),
            Done::Analysed { song, key, apply } if song == self.engine.snapshot().song => {
                self.key = key; // Q10
                if let Some(c) = apply(&mut self.view) {
                    self.view.aux.dirty = true;
                    self.send(c);
                }
            }
            Done::Analysed { .. } => {} // a song replaced meanwhile
            // Q20:
            Done::Saved {
                manual,
                song,
                result,
            } => match result {
                Ok(()) => {
                    if manual {
                        self.status = now("files-session-saved");
                    }
                }
                Err(e) => {
                    // The old song's failure is a status line only: the autosave is the new song's.
                    if song == self.song_id {
                        self.auto.failed(self.view.aux.clock);
                    }
                    self.status = now_args("files-session-not-saved", &[("error", e)]);
                }
            },
            Done::Failed(e) => self.status = now_args("qt-job-failed", &[("error", e)]),
            // Q11:
            Done::Export(u) => self.export.get_mut().apply(u),
            // Q10:
            Done::Stems(song, run, u)
                if song == self.engine.snapshot().song && run == self.stems.run =>
            {
                self.stems_update(u)
            }
            Done::Stems(..) => {} // a song replaced meanwhile
        }
    }

    /// Q12: the file name of the song whose session may be reused ("Is this the same song?"),
    /// `None` when no question is open.
    pub fn relink_name(&self) -> Option<String> {
        self.ask.as_ref().map(|(p, ..)| {
            p.file_name().map_or_else(
                || p.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            )
        })
    }

    /// Q12: answers the relink question: yes reuses the old session, no starts a fresh one.
    pub fn answer_relink(&mut self, yes: bool) {
        if let Some((path, y, n)) = self.ask.take() {
            self.engine.send(Command::Load { path: path.clone() });
            self.pending = Some((path, Some(if yes { y } else { n })));
        }
    }

    // Q11: export (the page is `export.rs`; the job runs on the worker, never on this thread).

    /// The loaded song's path.
    pub fn song_path(&self) -> Option<&std::path::Path> {
        self.song.as_ref().map(|(p, _)| p.as_path())
    }

    /// The running export's progress, or the last outcome.
    pub fn export_report(&self) -> crate::export::Report {
        self.export.borrow().clone()
    }

    /// Queues an export of the loaded song with `o` and the view's speed, pitch and effects.
    /// An existing target is refused unless `replace`.
    pub fn start_export(
        &self,
        o: &lento_control::ExportOpts,
        replace: bool,
    ) -> Result<(), crate::export::StartError> {
        use crate::export::StartError;
        if self.export.borrow().running {
            return Err(StartError::Other(now("qt-export-busy")));
        }
        let mut req =
            crate::export::request(o, &self.view, self.song_path()).map_err(StartError::Other)?;
        req.overwrite = replace;
        // Q25: with stems loaded the song is rendered from them at the current mix.
        if let (Some(pcm), Some(m)) = (&self.stem_pcm, self.view.aux.stems.as_ref()) {
            req.stems = Some((pcm.clone(), m.levels(&self.view.session.stems)));
        }
        if req.needs_confirm() {
            return Err(StartError::Exists);
        }
        if !self.worker.submit(Job::Export(Box::new(req))) {
            return Err(StartError::Other(now_args(
                "qt-job-failed",
                &[("error", "no worker thread".into())],
            )));
        }
        let mut rep = self.export.borrow_mut();
        *rep = crate::export::Report {
            running: true,
            finished: rep.finished,
            ..Default::default()
        };
        Ok(())
    }

    /// Asks the running export to stop; the report says when it has.
    pub fn cancel_export(&self) {
        let _ = self.worker.submit(Job::CancelExport);
    }

    pub fn toggle_play(&mut self) {
        self.act(Action::TogglePlay);
    }

    pub fn play(&mut self) {
        if self.view.state != PlayState::Playing {
            self.act(Action::TogglePlay);
        }
    }

    pub fn pause(&mut self) {
        if self.view.state == PlayState::Playing {
            self.act(Action::TogglePlay);
        }
    }

    /// Seconds of the song.
    pub fn seek(&mut self, t: f64) {
        self.clock();
        for c in self.view.click_seek(t) {
            self.send(c);
        }
    }

    /// Percent (100 = original speed).
    pub fn set_speed(&mut self, pct: f64) {
        let d = pct - self.view.speed.percent();
        if d != 0.0 {
            self.act(Action::SpeedStep(d));
        }
    }

    // Q24: BPM typed and tap tempo (control's prompt and tap rules, as in the egui window).
    /// Typed BPM: the grid gets this tempo (bad or non-positive values give control's message).
    pub fn set_bpm(&mut self, bpm: f64) {
        self.clock();
        let p = lento_control::Prompt {
            kind: lento_control::PromptKind::Bpm,
            buf: format!("{bpm}"),
        };
        self.view.aux.dirty = true;
        for c in lento_control::actions::commit(&mut self.view, p) {
            self.send(c);
        }
    }

    pub fn clear_bpm(&mut self) {
        self.act(Action::ClearGrid);
    }

    /// One tap (needs playback; four taps in a series set the tempo).
    pub fn tap(&mut self) {
        self.act(Action::Tap);
    }

    /// Semitones, rounded to cents.
    pub fn set_pitch(&mut self, semitones: f64) {
        let d = (semitones * 100.0).round() as i32 - self.view.pitch.total_cents();
        if d != 0 {
            self.act(Action::PitchStep(d));
        }
    }

    /// A loop from `a` to `b` (any order): a new loop turns looping on, an existing one
    /// moves and keeps looping on or off (`View::edit_region`, SPEC-GUI-010 AC9).
    pub fn set_loop(&mut self, a: f64, b: f64) {
        self.clock();
        let c = self.view.edit_region(a.min(b), a.max(b));
        self.send(c);
    }

    pub fn set_loop_on(&mut self, on: bool) {
        if on != self.view.looping {
            self.act(Action::ToggleLoop);
        }
    }

    // Q4: the waveform gestures, all through control's mouse methods (SPEC-GUI-010).
    /// Drag from `p` to `q`: a new loop, looping on, play from A (grid snap unless `free`).
    pub fn drag_loop(&mut self, p: f64, q: f64, free: bool) {
        self.edit(|v| v.drag_loop(p, q, free));
    }

    /// Move the A or B flag to `t`; looping stays on or off (SPEC-GUI-010 AC9).
    pub fn drag_flag(&mut self, is_a: bool, t: f64, free: bool) {
        self.edit(|v| v.drag_flag(is_a, t, free));
    }

    /// Shift+drag release: extend the loop to `t`.
    pub fn extend_loop(&mut self, t: f64, free: bool) {
        self.edit(|v| v.extend_loop(t, free));
    }

    // Q8: a user edit of the loops and markers through control; like the egui window it
    // marks the session changed (`dirty`) and the loop the user's (`keyed`), and clears the
    // message so the edit's own shows. The page's methods are in `loops.rs`.
    /// Like [`Player::edit`] without marking the session changed (startup values).
    pub fn edit_quiet(&mut self, f: impl FnOnce(&mut View) -> Vec<Command>) {
        for c in f(&mut self.view) {
            self.send(c);
        }
    }

    pub fn edit(&mut self, f: impl FnOnce(&mut View) -> Vec<Command>) {
        self.clock();
        self.view.msg.clear();
        let cmds = f(&mut self.view);
        (self.view.aux.dirty, self.view.aux.keyed) = (true, true);
        for c in cmds {
            self.send(c);
        }
    }

    pub fn set_dragging(&mut self, on: bool) {
        self.drive.dragging = on;
    }

    /// One tick on the GUI thread: drain events, read the snapshot, move the playhead
    /// estimate; returns the fields that changed since the last tick.
    pub fn tick(&mut self, now: Instant) -> Changed {
        self.view.aux.clock = now.duration_since(self.t0).as_secs_f64();
        self.autosave(); // Q20
        self.nav_in();
        while let Ok(ev) = self.events.try_recv() {
            self.drained += 1;
            self.on_event(ev, now);
        }
        // Q12: the playlist asked for a track (the end of a song, next/previous key).
        let requested = self.view.aux.nav.take_request();
        self.nav_out();
        if let Some(p) = requested {
            self.open(p);
        }
        let snap = self.engine.snapshot();
        self.view.state = snap.state;
        if let Some(d) = snap.duration {
            self.view.duration = d.secs();
        }
        let region = self.view.region.filter(|_| self.view.looping);
        self.head.feed(
            snap.position.secs(),
            snap.state,
            snap.params.speed.ratio(),
            region.map(|r| (r.a().secs(), r.b().secs())),
            now,
        );
        self.view.take_pos(self.head.at(now));
        self.undo.observe(&self.view, snap.song); // Q23
        for c in self.driver.observe(&mut self.view) {
            self.send(c);
        }
        self.send_chimes();
        if !self.view.msg.is_empty() {
            self.status = std::mem::take(&mut self.view.msg);
        }
        let next = self.shown_now();
        let changed = Changed::between(&self.shown, &next);
        self.shown = next;
        changed
    }

    fn shown_now(&self) -> Shown {
        let v = &self.view;
        let playing = v.state == PlayState::Playing;
        Shown {
            state: format!("{:?}", v.state).to_lowercase(),
            playing,
            position: v.pos,
            duration: v.duration,
            speed: v.speed.percent(),
            pitch: f64::from(v.pitch.total_cents()) / 100.0,
            loop_a: v.region.map_or(-1.0, |r| r.a().secs()),
            loop_b: v.region.map_or(-1.0, |r| r.b().secs()),
            loop_on: v.looping,
            status: self.status.clone(),
            frame_driven: self.drive.frame_driven(playing),
            bpm: v.aux.grid.map_or(0.0, |g| g.bpm()), // Q24
        }
    }

    fn on_event(&mut self, ev: Event, now: Instant) {
        let pending_path = self.pending.as_ref().map(|p| p.0.clone());
        if let Event::LoopChanged(l) = &ev {
            self.loop_seen = Some(*l); // Q21
        }
        match &ev {
            Event::Loaded { info } if pending_path.as_ref() == Some(&info.path) => {
                if let Some((path, ctx)) = self.pending.take() {
                    self.switch(path, ctx);
                }
                return;
            }
            // A song superseded by a later open: its session is not the one to restore.
            Event::Loaded { .. } if pending_path.is_some() => return,
            Event::Warning(EngineWarning::LoadFailed(w)) if pending_path.is_some() => {
                if let Some(p) = &pending_path {
                    self.view.aux.nav.failed(p); // Q12 (the nav is in the view during a tick)
                }
                self.pending = None;
                self.status = now_args("warn-load-failed", &[("error", w.to_string())]);
            }
            Event::Error(e) => {
                if let Some(p) = &pending_path {
                    self.view.aux.nav.failed(p);
                }
                self.pending = None;
                self.status = e.to_string();
            }
            // Q11: readable texts for the other engine warnings (clamped values, rejections).
            Event::Warning(w) if !matches!(w, EngineWarning::LoadFailed(_)) => {
                self.status = crate::errtext::engine_warning(w);
            }
            Event::LoopWrapped { .. } => {
                self.head.wrapped(now);
                for c in self.driver.on_wrap(&mut self.view) {
                    self.send(c);
                }
            }
            Event::Decoded { .. } => {
                self.analyse();
                self.start_stems(Kind::Lookup); // Q10: cached stems load by themselves
            }
            _ => {}
        }
        if self.song.is_some() {
            apply(ev, &mut self.view);
        }
    }

    /// The engine has the new song: a fresh view with its session, restored (plays at once).
    fn switch(&mut self, path: PathBuf, ctx: Option<Box<SessionCtx>>) {
        self.save(false); // Q20: the old song's session, before the view is replaced
        let session = ctx
            .as_ref()
            .filter(|c| c.existed)
            .map(|c| c.session.clone())
            .unwrap_or_default();
        let clock = self.view.aux.clock;
        let mut nav = std::mem::take(&mut self.view.aux.nav); // Q12: the playlist carries over
        nav.note_opened(&path);
        self.view = new_view(session, self.view.speed, self.view.pitch);
        self.view.aux.nav = nav;
        self.view.aux.clock = clock;
        self.view.duration = self.engine.snapshot().duration.map_or(0.0, |d| d.secs());
        if self.view.session != Session::default() {
            for c in param_commands(&mut self.view) {
                send_counted(&self.engine, &mut self.view, c);
            }
        }
        let init = Init {
            path: path.clone(),
            start: None,
            paused: false,
            flags: Default::default(),
            loop_name: None,
            offset_ms: 0,
        };
        restore(&self.engine, &mut self.view, &init);
        // The previous song's analysis is of no use now (its result would be dropped).
        let ok = self.worker.submit(Job::StopAnalysis);
        self.worker_alive(ok);
        // Q10: nor are its stems job, its key or its panel state.
        let _ = self.worker.submit(Job::CancelStems);
        self.stems = StemsState {
            run: self.stems.run + 1,
            ..Default::default()
        };
        self.key = None;
        self.stem_pcm = None; // Q25
        if let Some(w) = ctx.as_ref().map(|c| c.warnings.join("; ")) {
            self.status = w;
        }
        self.song = Some((
            path,
            ctx.map(|c| std::sync::Arc::new(crate::worker::Shared::new(*c))),
        ));
        self.auto = Autosave::new(); // Q20
        self.song_id = self.engine.snapshot().song;
    }

    /// The song is fully decoded: analyse it on the worker (tempo grid), if analyses are on.
    fn analyse(&mut self) {
        let (Some(cache), Some((path, _))) = (&self.setup.analysis_cache, &self.song) else {
            return;
        };
        if let Some(pcm) = self.engine.song_pcm() {
            let ok = self.worker.submit(Job::Analyse {
                song: self.engine.snapshot().song,
                path: path.clone(),
                pcm,
                cache: cache.clone(),
            });
            self.worker_alive(ok);
        }
    }

    /// A job could not be queued (the worker thread is gone): say so on the status line.
    fn worker_alive(&mut self, ok: bool) {
        if !ok {
            self.status = now_args("qt-job-failed", &[("error", "no worker thread".into())]);
        }
    }

    fn clock(&mut self) {
        self.view.aux.clock = self.t0.elapsed().as_secs_f64();
    }

    // Q9: the trainer and mix pages (`trainer.rs`, `mix.rs`).
    pub fn driver(&self) -> &TrainerDriver {
        &self.driver
    }

    /// Run `f` on the trainer driver and the view; send the commands it returns.
    pub fn run_driver(&mut self, f: impl FnOnce(&mut TrainerDriver, &mut View) -> Vec<Command>) {
        self.clock();
        for c in f(&mut self.driver, &mut self.view) {
            self.send(c);
        }
    }

    /// Change the view directly (settings that have no command, saved with the session).
    pub fn edit_view(&mut self, f: impl FnOnce(&mut View)) {
        f(&mut self.view);
    }

    /// One chime cue per target reached (TRAIN-002 AC4); the driver checks the setting.
    fn send_chimes(&mut self) {
        while self.driver.take_chime() {
            self.chimes_sent += 1;
            self.send(lento_control::trainer_ui::chime());
        }
    }

    /// Chime cues sent to the engine so far (tests).
    pub fn chimes_sent(&self) -> u32 {
        self.chimes_sent
    }

    /// An engine event as `tick` handles it (tests send `LoopWrapped` this way).
    pub fn handle_event(&mut self, ev: Event, now: Instant) {
        self.on_event(ev, now);
        self.send_chimes();
    }
    // End Q9.

    // Q10: stems panel, mixer strip and key label (`stems.rs`); the jobs run on the worker.
    pub fn stems_state(&self) -> &StemsState {
        &self.stems
    }

    pub fn stems_setup(&self) -> Option<&StemsSetup> {
        self.stems_setup.as_ref()
    }

    /// Turns the stems panel on with `setup` (the app does; tests inject fakes).
    pub fn set_stems_setup(&mut self, setup: StemsSetup) {
        self.stems_setup = Some(setup);
    }

    /// The song's detected key: tonic (0 = C) and minor.
    pub fn key(&self) -> Option<(u8, bool)> {
        self.key
    }

    /// Queues a stems job for the loaded, decoded song; a running one is replaced.
    pub fn start_stems(&mut self, kind: Kind) {
        let (Some(setup), Some((path, _))) = (self.stems_setup.clone(), self.song.as_ref()) else {
            return;
        };
        let lookup = matches!(kind, Kind::Lookup);
        if lookup && self.stems.busy {
            return; // never replace a split the user started
        }
        let resplit = match &kind {
            Kind::Resplit { parent, .. } => Some(parent.clone()),
            _ => None,
        };
        let req = stems::Request {
            song: self.engine.snapshot().song,
            run: self.stems.run + 1,
            path: path.clone(),
            pcm: if lookup { None } else { self.engine.song_pcm() },
            setup,
            model: self.view.session.stems.model.clone(),
            kind,
        };
        if self.worker.submit(Job::Stems(Box::new(req))) {
            self.stems.run += 1;
            // A look-up is quiet: the panel is not busy until the user asks for a split.
            if !lookup {
                self.stems.begin(resplit);
            }
        } else {
            self.worker_alive(false);
        }
    }

    /// Stops the running stems job.
    pub fn cancel_stems(&mut self) {
        let _ = self.worker.submit(Job::CancelStems);
        self.stems.run += 1; // a result already queued is ignored
        self.stems.busy = false;
    }

    fn stems_update(&mut self, u: stems::Update) {
        if let stems::Update::Failed(e) = &u {
            self.status = e.clone();
        }
        let Some(l) = self.stems.apply(u) else {
            return;
        };
        let l = *l;
        self.stem_pcm = Some(l.tracks.pcm().clone()); // Q25
        lento_control::session::load_stems(
            &self.engine,
            &mut self.view,
            l.tracks,
            l.names,
            &l.model,
        );
        self.view.aux.dirty = true;
        self.status = l.warning.unwrap_or_else(|| now("stems-ready"));
    }
    // End Q10.

    // Q20: saving the session, as the egui window does (`files.rs`): Ctrl+S, a song switch,
    // the debounced autosave, and the close.

    /// The session as it is now (the view synced into it, with the position).
    fn session_now(&mut self) -> Session {
        lento_control::session::sync(&mut self.view);
        self.view.session.position_s = self.view.pos;
        self.view.session.clone()
    }

    /// Saves the open song's session on the worker (file I/O stays off the GUI thread).
    /// `manual`: Ctrl+S, which reports the result in the status line.
    pub fn save(&mut self, manual: bool) {
        let Some((_, ctx)) = &self.song else { return };
        let Some(ctx) = ctx.clone() else {
            if manual {
                self.status = now("files-sessions-off");
            }
            return;
        };
        let session = Box::new(self.session_now());
        let seq = ctx.stamp();
        let song = self.song_id;
        let ok = self.worker.submit(Job::Save {
            ctx,
            seq,
            song,
            session,
            manual,
        });
        self.worker_alive(ok);
    }

    fn autosave(&mut self) {
        if self.song.is_none() {
            return;
        }
        let now = self.view.aux.clock;
        if std::mem::take(&mut self.view.aux.dirty) {
            self.auto.changed(now);
        }
        if self.auto.due(now) {
            self.save(false);
            self.auto.saved();
        }
    }

    /// The last save, on the GUI thread (the window is closing or the player is dropped): the
    /// worker is cancelled and its queue dropped on exit, so this one is written here. It is one
    /// small file; the only wait is for a save the worker is already writing (the shared lock),
    /// bounded to `QUIT_WAIT` so a stuck disk cannot hold the exit forever.
    pub fn save_final(&mut self) {
        const QUIT_WAIT: std::time::Duration = std::time::Duration::from_secs(2);
        let Some((_, Some(ctx))) = self.song.clone() else {
            return;
        };
        let session = self.session_now();
        let seq = ctx.stamp(); // newer than every queued snapshot: none of them lands after it
        let (tx, rx) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("final-save".into())
            .spawn(move || {
                let _ = tx.send(write_session(&ctx, seq, &session));
            });
        if spawned.is_err() {
            return;
        }
        match rx.recv_timeout(QUIT_WAIT) {
            Ok(Ok(())) | Err(_) => {}
            Ok(Err(e)) => self.status = now_args("files-session-not-saved", &[("error", e)]),
        }
    }

    // Q23: loop undo and redo, as egui's `UiAction::Undo` / `Redo`.
    pub fn undo(&mut self) {
        for c in self.undo.undo(&mut self.view) {
            self.send(c);
        }
    }

    pub fn redo(&mut self) {
        for c in self.undo.redo(&mut self.view) {
            self.send(c);
        }
    }
    // End Q23.

    /// Run a player action through the planner (a key, a button).
    pub fn apply_action(&mut self, a: Action) {
        self.act(a);
    }

    fn act(&mut self, a: Action) {
        self.clock();
        // As the egui window: a key may change the session and the loop (Q8).
        (self.view.aux.dirty, self.view.aux.keyed) = (true, true);
        self.nav_in();
        let cmds = plan(&mut self.view, a).commands;
        self.nav_out();
        for c in cmds {
            self.send(c);
        }
    }

    /// Q12: the active playlist's `Nav` goes into the view (the set keeps a blank in its place).
    fn nav_in(&mut self) {
        let mut set = self
            .lists
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(n) = set.active_nav_mut() {
            std::mem::swap(&mut self.view.aux.nav, n);
        }
    }

    /// Q12: and back (always paired with `nav_in` inside one method, so the active list cannot
    /// change in between).
    fn nav_out(&mut self) {
        let mut set = self
            .lists
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(n) = set.active_nav_mut() {
            std::mem::swap(&mut self.view.aux.nav, n);
        }
    }

    fn send(&mut self, c: Command) {
        self.view.note_sent(&c);
        self.engine.send(c);
    }
}

#[cxx_qt::bridge]
pub mod qobject {
    // SAFETY: only declares `QString` as cxx-qt-lib's own type; no foreign function here.
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    extern "RustQt" {
        /// The player seen by QML as `PlayerModel { }`. Properties are read-only; QML changes
        /// them through the invokables. Loop edges are -1 without a loop.
        #[qobject]
        #[qml_element]
        #[qproperty(QString, state, READ, NOTIFY)]
        #[qproperty(bool, playing, READ, NOTIFY)]
        #[qproperty(f64, position, READ, NOTIFY)]
        #[qproperty(f64, duration, READ, NOTIFY)]
        #[qproperty(f64, speed, READ, NOTIFY)]
        #[qproperty(f64, pitch, READ, NOTIFY)]
        #[qproperty(f64, loop_a, cxx_name = "loopA", READ, NOTIFY)]
        #[qproperty(f64, loop_b, cxx_name = "loopB", READ, NOTIFY)]
        #[qproperty(bool, loop_on, cxx_name = "loopOn", READ, NOTIFY)]
        #[qproperty(QString, status, READ, NOTIFY)]
        #[qproperty(bool, frame_driven, cxx_name = "frameDriven", READ, NOTIFY)]
        #[qproperty(f64, bpm, READ, NOTIFY)]
        #[qproperty(i32, idle_interval, cxx_name = "idleInterval", READ, CONSTANT)]
        type PlayerModel = super::PlayerModelRust;

        /// One frame tick (`FrameAnimation` while `frameDriven`, else the idle `Timer`).
        #[qinvokable]
        fn tick(self: Pin<&mut PlayerModel>);
        /// A local file path.
        #[qinvokable]
        fn open(self: Pin<&mut PlayerModel>, path: &QString);
        #[qinvokable]
        #[cxx_name = "togglePlay"]
        fn toggle_play(self: Pin<&mut PlayerModel>);
        #[qinvokable]
        fn play(self: Pin<&mut PlayerModel>);
        #[qinvokable]
        fn pause(self: Pin<&mut PlayerModel>);
        #[qinvokable]
        fn seek(self: Pin<&mut PlayerModel>, secs: f64);
        #[qinvokable]
        #[cxx_name = "setSpeed"]
        fn set_speed(self: Pin<&mut PlayerModel>, percent: f64);
        #[qinvokable]
        #[cxx_name = "setPitch"]
        fn set_pitch(self: Pin<&mut PlayerModel>, semitones: f64);
        // Q24
        #[qinvokable]
        #[cxx_name = "setBpm"]
        fn set_bpm(self: Pin<&mut PlayerModel>, bpm: f64);
        #[qinvokable]
        #[cxx_name = "clearBpm"]
        fn clear_bpm(self: Pin<&mut PlayerModel>);
        #[qinvokable]
        fn tap(self: Pin<&mut PlayerModel>);
        #[qinvokable]
        #[cxx_name = "setLoop"]
        fn set_loop(self: Pin<&mut PlayerModel>, a: f64, b: f64);
        #[qinvokable]
        #[cxx_name = "setLoopOn"]
        fn set_loop_on(self: Pin<&mut PlayerModel>, on: bool);
        #[qinvokable]
        #[cxx_name = "setDragging"]
        fn set_dragging(self: Pin<&mut PlayerModel>, on: bool);
        // Q12: the relink question. `relinkName()` is "" without one; `relinkChanged` fires
        // when a question opens or is answered.
        #[qinvokable]
        #[cxx_name = "relinkName"]
        fn relink_name(self: &PlayerModel) -> QString;
        #[qinvokable]
        #[cxx_name = "answerRelink"]
        fn answer_relink(self: Pin<&mut PlayerModel>, yes: bool);
        #[qsignal]
        #[cxx_name = "relinkChanged"]
        fn relink_changed(self: Pin<&mut PlayerModel>);
        // Q4: waveform gestures and the Edit menu (control's mouse methods and `SetA`/`SetB`).
        #[qinvokable]
        #[cxx_name = "dragLoop"]
        fn drag_loop(self: Pin<&mut PlayerModel>, from: f64, to: f64, free: bool);
        #[qinvokable]
        #[cxx_name = "dragFlag"]
        fn drag_flag(self: Pin<&mut PlayerModel>, is_a: bool, t: f64, free: bool);
        #[qinvokable]
        #[cxx_name = "extendLoop"]
        fn extend_loop(self: Pin<&mut PlayerModel>, t: f64, free: bool);
        #[qinvokable]
        #[cxx_name = "setAAtPlayhead"]
        fn set_a_at_playhead(self: Pin<&mut PlayerModel>);
        #[qinvokable]
        #[cxx_name = "setBAtPlayhead"]
        fn set_b_at_playhead(self: Pin<&mut PlayerModel>);
        // Q8: named loops and markers (`loops.rs`; control's saved-loop and marker methods).
        #[qinvokable]
        #[cxx_name = "snapEdge"]
        fn snap_edge(self: &PlayerModel, t: f64, tol: f64) -> f64;
        #[qinvokable]
        #[cxx_name = "saveLoop"]
        fn save_loop(self: Pin<&mut PlayerModel>, name: &QString);
        #[qinvokable]
        #[cxx_name = "recallLoop"]
        fn recall_loop(self: Pin<&mut PlayerModel>, id: &QString);
        #[qinvokable]
        #[cxx_name = "renameLoop"]
        fn rename_loop(self: Pin<&mut PlayerModel>, id: &QString, name: &QString);
        #[qinvokable]
        #[cxx_name = "deleteLoop"]
        fn delete_loop(self: Pin<&mut PlayerModel>, id: &QString);
        #[qinvokable]
        #[cxx_name = "setLoopText"]
        fn set_loop_text(self: Pin<&mut PlayerModel>, id: &QString, a: &QString, b: &QString);
        #[qinvokable]
        #[cxx_name = "addMarkerAtPlayhead"]
        fn add_marker_at_playhead(self: Pin<&mut PlayerModel>);
        #[qinvokable]
        #[cxx_name = "deleteMarkerAtPlayhead"]
        fn delete_marker_at_playhead(self: Pin<&mut PlayerModel>);
        #[qinvokable]
        #[cxx_name = "renameMarker"]
        fn rename_marker(self: Pin<&mut PlayerModel>, id: &QString, name: &QString);
        #[qinvokable]
        #[cxx_name = "moveMarker"]
        fn move_marker(self: Pin<&mut PlayerModel>, id: &QString, t: f64);
        #[qinvokable]
        #[cxx_name = "deleteMarker"]
        fn delete_marker(self: Pin<&mut PlayerModel>, id: &QString);
        #[qinvokable]
        #[cxx_name = "setPractice"]
        fn set_practice(self: Pin<&mut PlayerModel>, key: &QString, value: &QString);
        #[qinvokable]
        #[cxx_name = "setRewindOnStop"]
        fn set_rewind_on_stop(self: Pin<&mut PlayerModel>, secs: f64);
        #[qinvokable]
        #[cxx_name = "applyPlayback"]
        fn apply_playback(self: Pin<&mut PlayerModel>, key: &QString, value: f64);
        #[qinvokable]
        #[cxx_name = "loopFromMarker"]
        fn loop_from_marker(self: Pin<&mut PlayerModel>, id: &QString);

        // Q9: the drawer pages' commands (`trainer::apply`, `mix::apply`); true when the
        // name is known.
        #[qinvokable]
        #[cxx_name = "trainerAct"]
        fn trainer_act(self: Pin<&mut PlayerModel>, name: &QString, value: f64) -> bool;
        #[qinvokable]
        #[cxx_name = "mixAct"]
        fn mix_act(self: Pin<&mut PlayerModel>, name: &QString, value: f64) -> bool;
        // End Q9.
        // Q10: the stems panel and strip (`stems::apply`); true when the name is known.
        #[qinvokable]
        #[cxx_name = "stemsAct"]
        fn stems_act(self: Pin<&mut PlayerModel>, name: &QString, row: i32, value: f64) -> bool;
        // End Q10.
        /// A key press (`QKeyEvent` key, modifiers, text) from the window-level filter: runs
        /// the bound player action and returns "act"; a window-level action returns its name
        /// (`keys::ui_name`); "" when the key is not bound (SPEC-GUI-020).
        #[qinvokable]
        #[cxx_name = "handleKey"]
        fn handle_key(
            self: Pin<&mut PlayerModel>,
            key: i32,
            modifiers: i32,
            text: &QString,
            repeat: bool,
        ) -> QString;

        // Q20: Ctrl+S (async, reports in the status line) and the window close (synchronous).
        #[qinvokable]
        #[cxx_name = "saveSession"]
        fn save_session(self: Pin<&mut PlayerModel>);
        #[qinvokable]
        #[cxx_name = "closing"]
        fn closing(self: Pin<&mut PlayerModel>);

        // After every tick, changed or not: views that read the engine themselves (the
        // waveform's `WaveModel.sync`) follow it here. (A `///` comment on a signal makes
        // cxx-qt emit a public type without `Debug`.)
        #[qsignal]
        fn ticked(self: Pin<&mut PlayerModel>);
    }

    impl cxx_qt::Threading for PlayerModel {}
    impl cxx_qt::Initialize for PlayerModel {}
}

use core::pin::Pin;
use cxx_qt::{CxxQtType, Threading};
use cxx_qt_lib::QString;

/// Rust state behind `PlayerModel`: the properties as last emitted, and the player.
#[derive(Debug)]
pub struct PlayerModelRust {
    state: QString,
    playing: bool,
    position: f64,
    duration: f64,
    speed: f64,
    pitch: f64,
    loop_a: f64,
    loop_b: f64,
    loop_on: bool,
    status: QString,
    frame_driven: bool,
    bpm: f64, // Q24
    idle_interval: i32,
    player: Option<Player>,
}

impl PlayerModelRust {
    /// The presenter (`None` when no engine could start); `WaveModel.sync` reads it.
    pub fn player(&self) -> Option<&Player> {
        self.player.as_ref()
    }
}

impl Default for PlayerModelRust {
    fn default() -> Self {
        PlayerModelRust {
            state: QString::default(),
            playing: false,
            position: 0.0,
            duration: 0.0,
            speed: 100.0,
            pitch: 0.0,
            loop_a: -1.0,
            loop_b: -1.0,
            loop_on: false,
            status: QString::default(),
            frame_driven: false,
            bpm: 0.0, // Q24
            idle_interval: crate::tick::IDLE_INTERVAL_MS,
            player: None,
        }
    }
}

impl cxx_qt::Initialize for qobject::PlayerModel {
    fn initialize(mut self: Pin<&mut Self>) {
        crate::keys::install();
        let qt = self.qt_thread();
        // Worker results come back as queued calls on the GUI thread; after the model is
        // gone `queue` fails and the result is dropped.
        let deliver = move |d: Done| {
            let _ = qt.queue(move |mut m: Pin<&mut qobject::PlayerModel>| {
                let was = m.relink_name().to_string();
                if let Some(p) = m.as_mut().rust_mut().player.as_mut() {
                    p.done(d);
                }
                if m.relink_name().to_string() != was {
                    m.relink_changed(); // Q12
                }
            });
        };
        let setup = Setup {
            store: Store::from_env(),
            analysis_cache: lento_control::analysis::default_cache(),
            lists: Some(crate::files::shared()),
        };
        if let Some((engine, events, status)) = Player::start_engine() {
            let mut p = Player::new(engine, events, setup, deliver);
            p.set_stems_setup(StemsSetup::default()); // Q10
            p.set_status(status);
            if let Ok(c) = lento_config::load(&lento_config::Overrides {
                config: crate::style::config_path(), // Q21: LENTO_CONFIG wins (tests)
                ..Default::default()
            }) {
                p.init_rewind(c.config.playback.rewind_on_stop.unwrap_or(0.0));
                // Q21; quality only when the config names one (egui app.rs ~273).
                p.init_playback(
                    &crate::settings::PlayValues::from_config(&c.config),
                    c.config.file.quality.is_some(),
                );
                p.load_user_presets(&c.config); // Q26
            }
            self.as_mut().rust_mut().player = Some(p);
        }
        self.tick();
    }
}

/// A property's change signal.
type Signal = fn(Pin<&mut qobject::PlayerModel>);

impl qobject::PlayerModel {
    fn with(mut self: Pin<&mut Self>, f: impl FnOnce(&mut Player)) {
        if let Some(p) = self.as_mut().rust_mut().player.as_mut() {
            f(p);
        }
    }

    pub fn tick(mut self: Pin<&mut Self>) {
        let mut ticked = None;
        self.as_mut().with(|p| {
            let c = p.tick(Instant::now());
            ticked = (!c.is_empty()).then(|| (c, p.shown().clone()));
        });
        let Some((c, s)) = ticked else {
            self.emit_ticked_later();
            return;
        };
        // Copy only what changed, then emit its signal (QML re-reads nothing else).
        let mut r = self.as_mut().rust_mut();
        r.state = QString::from(&s.state);
        r.status = QString::from(&s.status);
        (r.playing, r.position, r.duration) = (s.playing, s.position, s.duration);
        (r.speed, r.pitch, r.frame_driven) = (s.speed, s.pitch, s.frame_driven);
        (r.loop_a, r.loop_b, r.loop_on) = (s.loop_a, s.loop_b, s.loop_on);
        r.bpm = s.bpm; // Q24
        let emit: [(u16, Signal); 12] = [
            (Changed::STATE, Self::state_changed),
            (Changed::PLAYING, Self::playing_changed),
            (Changed::POSITION, Self::position_changed),
            (Changed::DURATION, Self::duration_changed),
            (Changed::SPEED, Self::speed_changed),
            (Changed::PITCH, Self::pitch_changed),
            (Changed::LOOP_A, Self::loop_a_changed),
            (Changed::LOOP_B, Self::loop_b_changed),
            (Changed::LOOP_ON, Self::loop_on_changed),
            (Changed::STATUS, Self::status_changed),
            (Changed::FRAME_DRIVEN, Self::frame_driven_changed),
            (Changed::BPM, Self::bpm_changed), // Q24
        ];
        for (bit, signal) in emit {
            if c.has(bit) {
                signal(self.as_mut());
            }
        }
        self.emit_ticked_later();
    }

    /// `ticked` is emitted from a queued call, after `tick` has returned: its QML handler calls
    /// `WaveModel::sync`, which reads this object through a shared reference, and no
    /// `Pin<&mut Self>` may be live then. If queueing fails the model is being destroyed, and
    /// nothing needs the signal.
    fn emit_ticked_later(self: Pin<&mut Self>) {
        let _ = self
            .qt_thread()
            .queue(|m: Pin<&mut qobject::PlayerModel>| m.ticked());
    }

    pub fn open(self: Pin<&mut Self>, path: &QString) {
        let path = PathBuf::from(path.to_string());
        self.with(|p| p.open(path));
    }

    // Q12
    pub fn relink_name(&self) -> QString {
        let n = self.rust().player().and_then(Player::relink_name);
        n.map_or_else(QString::default, |n| QString::from(&n))
    }

    // Q12
    pub fn answer_relink(mut self: Pin<&mut Self>, yes: bool) {
        self.as_mut().with(|p| p.answer_relink(yes));
        self.relink_changed();
    }

    pub fn toggle_play(self: Pin<&mut Self>) {
        self.with(Player::toggle_play);
    }

    pub fn play(self: Pin<&mut Self>) {
        self.with(Player::play);
    }

    pub fn pause(self: Pin<&mut Self>) {
        self.with(Player::pause);
    }

    pub fn seek(self: Pin<&mut Self>, secs: f64) {
        self.with(|p| p.seek(secs));
    }

    pub fn set_speed(self: Pin<&mut Self>, percent: f64) {
        self.with(|p| p.set_speed(percent));
    }

    pub fn set_pitch(self: Pin<&mut Self>, semitones: f64) {
        self.with(|p| p.set_pitch(semitones));
    }

    // Q24
    pub fn set_bpm(self: Pin<&mut Self>, bpm: f64) {
        self.with(|p| p.set_bpm(bpm));
    }

    pub fn clear_bpm(self: Pin<&mut Self>) {
        self.with(|p| p.clear_bpm());
    }

    pub fn tap(self: Pin<&mut Self>) {
        self.with(|p| p.tap());
    }

    pub fn set_loop(self: Pin<&mut Self>, a: f64, b: f64) {
        self.with(|p| p.set_loop(a, b));
    }

    pub fn set_loop_on(self: Pin<&mut Self>, on: bool) {
        self.with(|p| p.set_loop_on(on));
    }

    pub fn set_dragging(self: Pin<&mut Self>, on: bool) {
        self.with(|p| p.set_dragging(on));
    }

    // Q4:
    pub fn drag_loop(self: Pin<&mut Self>, from: f64, to: f64, free: bool) {
        self.with(|p| p.drag_loop(from, to, free));
    }

    pub fn drag_flag(self: Pin<&mut Self>, is_a: bool, t: f64, free: bool) {
        self.with(|p| p.drag_flag(is_a, t, free));
    }

    pub fn extend_loop(self: Pin<&mut Self>, t: f64, free: bool) {
        self.with(|p| p.extend_loop(t, free));
    }

    pub fn set_a_at_playhead(self: Pin<&mut Self>) {
        self.with(|p| p.apply_action(Action::SetA));
    }

    pub fn set_b_at_playhead(self: Pin<&mut Self>) {
        self.with(|p| p.apply_action(Action::SetB));
    }

    // Q8:
    pub fn snap_edge(&self, t: f64, tol: f64) -> f64 {
        self.player().map_or(t, |p| p.snap_edge(t, tol))
    }

    pub fn save_loop(self: Pin<&mut Self>, name: &QString) {
        self.with(|p| p.save_loop(&name.to_string()));
    }

    pub fn recall_loop(self: Pin<&mut Self>, id: &QString) {
        self.with(|p| p.recall_loop(&id.to_string()));
    }

    pub fn rename_loop(self: Pin<&mut Self>, id: &QString, name: &QString) {
        self.with(|p| p.rename_loop(&id.to_string(), &name.to_string()));
    }

    pub fn delete_loop(self: Pin<&mut Self>, id: &QString) {
        self.with(|p| p.delete_loop(&id.to_string()));
    }

    pub fn set_loop_text(self: Pin<&mut Self>, id: &QString, a: &QString, b: &QString) {
        self.with(|p| p.set_loop_text(&id.to_string(), &a.to_string(), &b.to_string()));
    }

    pub fn add_marker_at_playhead(self: Pin<&mut Self>) {
        self.with(|p| p.apply_action(Action::AddMarker));
    }

    pub fn delete_marker_at_playhead(self: Pin<&mut Self>) {
        self.with(|p| p.apply_action(Action::DeleteMarker));
    }

    pub fn rename_marker(self: Pin<&mut Self>, id: &QString, name: &QString) {
        self.with(|p| p.rename_marker(&id.to_string(), &name.to_string()));
    }

    pub fn move_marker(self: Pin<&mut Self>, id: &QString, t: f64) {
        self.with(|p| p.move_marker(&id.to_string(), t));
    }

    pub fn delete_marker(self: Pin<&mut Self>, id: &QString) {
        self.with(|p| p.delete_marker(&id.to_string()));
    }

    pub fn set_practice(self: Pin<&mut Self>, key: &QString, value: &QString) {
        self.with(|p| p.set_practice(&key.to_string(), &value.to_string()));
    }

    pub fn set_rewind_on_stop(self: Pin<&mut Self>, secs: f64) {
        self.with(|p| p.set_rewind_on_stop(secs, crate::style::config_path()));
    }

    pub fn apply_playback(self: Pin<&mut Self>, key: &QString, value: f64) {
        self.with(|p| p.apply_playback(&key.to_string(), value)); // Q21
    }

    pub fn loop_from_marker(self: Pin<&mut Self>, id: &QString) {
        self.with(|p| p.loop_from_marker(&id.to_string()));
    }
    // Q9:
    pub fn trainer_act(self: Pin<&mut Self>, name: &QString, value: f64) -> bool {
        let name = name.to_string();
        let mut ok = false;
        self.with(|p| ok = crate::trainer::apply(p, &name, value));
        ok
    }

    pub fn mix_act(self: Pin<&mut Self>, name: &QString, value: f64) -> bool {
        let name = name.to_string();
        let mut ok = false;
        self.with(|p| ok = crate::mix::apply(p, &name, value));
        ok
    }
    // End Q9.

    // Q10:
    pub fn stems_act(self: Pin<&mut Self>, name: &QString, row: i32, value: f64) -> bool {
        let name = name.to_string();
        let mut ok = false;
        self.with(|p| ok = crate::stems::apply(p, &name, row, value));
        ok
    }
    // End Q10.

    // Q20:
    pub fn save_session(self: Pin<&mut Self>) {
        self.with(|p| p.save(true));
    }

    pub fn closing(self: Pin<&mut Self>) {
        self.with(Player::save_final);
    }

    pub fn handle_key(
        self: Pin<&mut Self>,
        key: i32,
        modifiers: i32,
        text: &QString,
        repeat: bool,
    ) -> QString {
        match crate::keys::resolve_repeat(key, modifiers, &text.to_string(), repeat) {
            crate::keys::Outcome::Swallow => QString::from("act"),
            crate::keys::Outcome::Unbound => QString::default(),
            crate::keys::Outcome::Act(a) => {
                self.with(|p| p.apply_action(a));
                QString::from("act")
            }
            // Q23: undo and redo act on the player; no window handles them.
            crate::keys::Outcome::Ui(
                u @ (lento_control::UiAction::Undo | lento_control::UiAction::Redo),
            ) => {
                if !repeat {
                    self.with(|p| match u {
                        lento_control::UiAction::Undo => p.undo(),
                        _ => p.redo(),
                    });
                }
                QString::from("act")
            }
            crate::keys::Outcome::Ui(u) => QString::from(crate::keys::ui_name(u)),
        }
    }
}

// Q20: the player going away (quit, `aboutToQuit`, a test dropping it) saves the open session.
impl Drop for Player {
    fn drop(&mut self) {
        self.save_final();
    }
}

// Q21: the playback settings of the settings dialog reach the engine and the view as egui's
// `apply_change` does (`apps/gui/src/app.rs`): quality, loop crossfade, pre-roll and count-in
// are engine commands (a quality change takes the engine's own off-RT stretcher swap), the
// nudge step is a view field and the playhead offset goes to the estimator.
impl Player {
    /// One setting by its `PlayValues::KEYS` name; unknown names and bad numbers are ignored.
    pub fn apply_playback(&mut self, key: &str, value: f64) {
        let v = crate::settings::PlayValues::default().with(key, value);
        if let Some(v) = v {
            self.apply_play_one(key, &v);
        }
    }

    fn apply_play_one(&mut self, key: &str, v: &crate::settings::PlayValues) {
        match key {
            "quality" => self.edit_quiet(|_| vec![Command::SetQuality(v.quality)]),
            "crossfade" => self.edit_quiet(|_| vec![Command::SetLoopCrossfade(v.crossfade_ms)]),
            "nudge" => self.edit_quiet(|view| {
                view.aux.nudge_step = f64::from(v.nudge_ms) / 1000.0;
                Vec::new()
            }),
            "preroll" => self.edit_quiet(|view| {
                view.aux.pr.pre_roll = v.pre_roll;
                vec![Command::SetPreRoll {
                    secs: v.pre_roll,
                    every_pass: view.aux.pr.every_pass,
                }]
            }),
            "countin" => self.edit_quiet(|view| {
                view.aux.pr.count_in = v.count_in;
                vec![Command::SetCountIn {
                    beats: v.count_in,
                    every_pass: view.aux.pr.every_pass,
                }]
            }),
            "offset" => self.head.set_offset_ms(v.offset_ms),
            _ => {}
        }
    }

    /// The config's values at startup; `quality` is sent only when `quality_set` (the config
    /// names one), as egui does, so the engine keeps its own default otherwise.
    pub fn init_playback(&mut self, v: &crate::settings::PlayValues, quality_set: bool) {
        for key in crate::settings::PlayValues::KEYS {
            if key != "quality" || quality_set {
                self.apply_play_one(key, v);
            }
        }
    }

    /// The playhead offset in use, ms.
    pub fn offset_ms(&self) -> i32 {
        self.head.offset_ms()
    }

    /// The engine's last loop echo (crossfade, pre-roll, count-in); `None` before any.
    pub fn loop_seen(&self) -> Option<&lento_engine::LoopSettings> {
        self.loop_seen.as_ref()
    }
}
