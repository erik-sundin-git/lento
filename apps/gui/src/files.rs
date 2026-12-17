// SPDX-License-Identifier: GPL-3.0-or-later
//! Open, drop, recent files and per-song sessions in the window (SPEC-GUI-012, SPEC-SESS-001,
//! SPEC-SESS-020/023). All file I/O (probing, the session lookup, saving, the recent list)
//! runs on helper threads; results come back through a channel and wake the UI.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use lento_control::session::{Init, apply, restore, send_counted};
use lento_control::{Opened, SessionCtx, View, new_view, open_song, param_commands, session::sync};
use lento_engine::{Command, Engine, EngineWarning, Event};
use lento_session::{Autosave, QUIET_S, Recent, Session, Store};

/// What a helper thread reports back.
enum Msg {
    /// A file was chosen in the dialog.
    Picked(PathBuf),
    /// The file decodes; `None` = no session store.
    Opened(PathBuf, Option<Opened>),
    /// The file cannot be opened: the reason for the user.
    Failed(PathBuf, String),
    Recent(Vec<Recent>),
    Saved {
        manual: bool,
    },
    SaveFailed(String),
    /// A note for the status line.
    Status(String),
    /// A playlist helper finished (`playlists.rs`).
    Playlist(crate::playlists::PlMsg),
}

/// What the dialog's outcome means: a file, a message, or nothing (cancelled).
fn dialog_msg(r: crate::dialog::Picked) -> Option<Msg> {
    match r {
        Ok(p) => p.map(Msg::Picked),
        Err(e) => Some(Msg::Status(e)),
    }
}

/// A song asked of the engine; its session takes over only when the engine has it.
struct Pending {
    init: Init,
    ctx: Option<SessionCtx>,
}

/// What the writer thread is asked to do, in order.
enum Job {
    Switch(Option<Box<SessionCtx>>),
    Save { session: Box<Session>, manual: bool },
    Refresh,
}

/// A changed file whose old session may be reused (SPEC-SESS-023).
struct Ask {
    path: PathBuf,
    yes: SessionCtx,
    no: SessionCtx,
}

pub struct Files {
    pub(crate) store: Option<Store>,
    wake: egui::Context,
    tx: mpsc::Sender<Msg>,
    rx: mpsc::Receiver<Msg>,
    writer: Option<mpsc::Sender<Job>>,
    writer_thread: Option<JoinHandle<()>>,
    /// The one player view: the session wiring here, the waveform and gestures in `App`.
    pub(crate) view: View,
    auto: Autosave,
    t0: Instant,
    /// The song is loading: switch to its session when its `Loaded` arrives. Until then
    /// (and if the load fails) the old song and its session stay.
    pending: Option<Pending>,
    ask: Option<Ask>,
    recent: Vec<Recent>,
    status: Option<String>,
    /// There is a session to save to.
    has_session: bool,
    song_loaded: bool,
    /// The open song's path (the Export tab reads it).
    pub(crate) song: Option<PathBuf>,
    /// Where stems are cached and which backend splits (M5-09a).
    pub(crate) stems: crate::stems_panel::StemsSetup,
    /// The cached-stems look-up started by the last `switch` (taken by the Stems panel).
    pub(crate) stems_load: Option<crate::stems_panel::CachedLoad>,
    /// The sidebar asked for "Batch export playlist..." (the app starts it).
    pub(crate) batch_request: bool,
    /// Where the sidebar was drawn last frame (a drop there adds to the playlist).
    pub(crate) list_rect: Option<egui::Rect>,
}

impl std::fmt::Debug for Files {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Files").finish_non_exhaustive()
    }
}

impl Files {
    pub fn new(wake: egui::Context) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            store: None,
            wake,
            tx,
            rx,
            writer: None,
            writer_thread: None,
            view: new_view(Session::default(), Default::default(), Default::default()),
            auto: Autosave::new(),
            t0: Instant::now(),
            pending: None,
            ask: None,
            recent: Vec::new(),
            status: None,
            has_session: false,
            song_loaded: false,
            song: None,
            stems: Default::default(),
            stems_load: None,
            batch_request: false,
            list_rect: None,
        }
    }

    /// Where sessions are kept (`None` = no sessions, no recent list). Starts the writer.
    pub fn set_session_dir(&mut self, dir: Option<PathBuf>) {
        self.finish();
        self.store = dir.map(Store::new);
        let Some(store) = self.store.clone() else {
            return;
        };
        let (jtx, jrx) = mpsc::channel::<Job>();
        let (tx, wake) = (self.tx.clone(), self.wake.clone());
        self.writer_thread = Some(std::thread::spawn(move || writer(store, jrx, tx, wake)));
        let _ = jtx.send(Job::Refresh);
        self.writer = Some(jtx);
    }

    /// Seconds since start: `View::aux.clock` for the autosave and the loop keys.
    pub(crate) fn clock(&self) -> f64 {
        self.t0.elapsed().as_secs_f64()
    }

    /// The recent songs, newest first.
    pub fn recent(&self) -> &[Recent] {
        &self.recent
    }

    /// Whether the open song's session is set up (its `Loaded` switch ran), so a save writes it.
    /// `view().duration` alone can come first: `App` copies it from the engine every frame.
    pub fn has_session(&self) -> bool {
        self.song_loaded && self.has_session
    }

    /// Whether the open song is fully set up: its `Loaded` switch ran, no other open is pending
    /// and the engine has echoed every params command of the restore. Tests wait for this, not
    /// for `view().duration`, which `App` copies from the engine before the switch.
    pub fn ready(&self) -> bool {
        self.song_loaded && self.pending.is_none() && self.view.aux.pending_params == 0
    }

    /// The session view of the open song (what is saved).
    pub fn view(&self) -> &View {
        &self.view
    }

    /// Shows a message on the status line.
    pub(crate) fn set_status(&mut self, m: String) {
        self.status = Some(m);
    }

    /// A message for the status line, once.
    pub fn take_status(&mut self) -> Option<String> {
        self.status.take()
    }

    /// The relink question is showing.
    pub fn asking(&self) -> bool {
        self.ask.is_some()
    }

    /// The file dialog (portal) runs on its own thread.
    pub fn open_dialog(&self) {
        let (tx, wake) = (self.tx.clone(), self.wake.clone());
        std::thread::spawn(move || {
            if let Some(m) = dialog_msg(crate::dialog::pick_file()) {
                let _ = tx.send(m);
                wake.request_repaint();
            }
        });
    }

    /// Opens `path`: probe and session lookup off the UI thread. A file that cannot be
    /// opened is a message and the current song keeps playing (SPEC-PLAY-001 AC4).
    pub fn open(&self, path: PathBuf) {
        let (tx, wake, store) = (self.tx.clone(), self.wake.clone(), self.store.clone());
        std::thread::spawn(move || {
            let msg = match lento_engine::probe(&path) {
                Err(e) => Msg::Failed(path, e.to_string()),
                Ok(_) => match store.as_ref().map(|s| open_song(s, &path)).transpose() {
                    Ok(o) => Msg::Opened(path, o),
                    // A broken store must not stop the song: play without a session.
                    Err(e) => {
                        let _ =
                            tx.send(Msg::Status(tr!("files-sessions-unavailable", "error" => e)));
                        Msg::Opened(path, None)
                    }
                },
            };
            let _ = tx.send(msg);
            wake.request_repaint();
        });
    }

    /// A file dropped on the window. Ctrl+O and Ctrl+S come through the key map (`keys`).
    pub fn handle_input(&mut self, ctx: &egui::Context) {
        let dropped: Vec<_> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect()
        });
        let over = self
            .list_rect
            .take()
            .zip(ctx.pointer_latest_pos())
            .is_some_and(|(r, p)| r.contains(p));
        crate::playlists::dropped(self, dropped, over);
    }

    /// Runs `f` on a helper thread; its message comes back through `tick`.
    pub(crate) fn spawn_list(
        &self,
        f: impl FnOnce() -> Option<crate::playlists::PlMsg> + Send + 'static,
    ) {
        self.spawn_lists(move || f().into_iter().collect());
    }

    /// Like `spawn_list`, with any number of messages, delivered in order.
    pub(crate) fn spawn_lists(
        &self,
        f: impl FnOnce() -> Vec<crate::playlists::PlMsg> + Send + 'static,
    ) {
        let (tx, wake) = (self.tx.clone(), self.wake.clone());
        std::thread::spawn(move || {
            let msgs = f();
            if !msgs.is_empty() {
                for m in msgs {
                    let _ = tx.send(Msg::Playlist(m));
                }
                wake.request_repaint();
            }
        });
    }

    /// Ctrl+S: save the session now.
    pub fn save_now(&mut self, engine: &Engine) {
        self.queue_save(engine, true);
    }

    /// Once per frame: helper results, the clock, the autosave.
    pub fn tick(&mut self, engine: &Engine) {
        while let Ok(m) = self.rx.try_recv() {
            match m {
                Msg::Picked(p) => self.open(p),
                Msg::Failed(p, why) => {
                    let name = p.file_name().map_or_else(
                        || p.display().to_string(),
                        |n| n.to_string_lossy().into_owned(),
                    );
                    self.status = Some(tr!("files-cannot-open", "name" => name, "why" => why));
                    self.view.aux.nav.failed(&p);
                }
                Msg::Opened(p, Some(Opened::Relink { yes, no })) => {
                    self.ask = Some(Ask {
                        path: p,
                        yes: *yes,
                        no: *no,
                    });
                }
                Msg::Opened(p, Some(Opened::Ready(c))) => self.commit(engine, p, Some(*c)),
                Msg::Opened(p, None) => self.commit(engine, p, None),
                Msg::Recent(r) => self.recent = r,
                Msg::Status(m) => self.status = Some(m),
                Msg::Playlist(m) => crate::playlists::done(self, m),
                Msg::Saved { manual } => {
                    if manual {
                        self.status = Some(tr!("files-session-saved"));
                    }
                }
                Msg::SaveFailed(e) => {
                    self.auto.failed(self.t0.elapsed().as_secs_f64());
                    self.status = Some(tr!("files-session-not-saved", "error" => e));
                }
            }
        }
        // The playlist asked for a track (the end of a song, next/previous, a click).
        if let Some(p) = self.view.aux.nav.take_request() {
            self.open(p);
        }
        // A gap equal to the loop follows the loop and the speed (SPEC-LOOP-011 AC1).
        if let Some(c) = self.view.sync_gap() {
            engine.send(c);
        }
        if !self.song_loaded {
            return;
        }
        self.view.aux.clock = self.clock();
        // `view.pos` is the estimated playhead, set by `App::feed`.
        if std::mem::take(&mut self.view.aux.dirty) {
            self.auto.changed(self.view.aux.clock);
        }
        if self.auto.due(self.view.aux.clock) {
            self.queue_save(engine, false);
            self.auto.saved();
        } else if self.auto.dirty() {
            self.wake
                .request_repaint_after(Duration::from_secs_f64(QUIET_S));
        }
    }

    /// An engine event: the loaded song switches to its session and restores it; a failed
    /// load keeps the old one; the rest is the engine's echo.
    pub fn on_event(&mut self, engine: &Engine, ev: &Event) {
        match ev {
            Event::Loaded { info }
                if self
                    .pending
                    .as_ref()
                    .is_some_and(|p| p.init.path == info.path) =>
            {
                if let Some(p) = self.pending.take() {
                    self.switch(engine, p);
                }
            }
            // A song superseded by a later open: its session is not the one to restore.
            Event::Loaded { .. } if self.pending.is_some() => {}
            Event::Warning(EngineWarning::LoadFailed(_)) | Event::Error(_)
                if self.pending.is_some() =>
            {
                if let Some(p) = self.pending.take() {
                    self.view.aux.nav.failed(&p.init.path);
                }
                if self.song_loaded {
                    apply(ev.clone(), &mut self.view);
                }
            }
            e if self.song_loaded => apply(e.clone(), &mut self.view),
            _ => {}
        }
    }

    /// The song was probed: ask the engine for it. The session switches on `Loaded`.
    fn commit(&mut self, engine: &Engine, path: PathBuf, ctx: Option<SessionCtx>) {
        self.pending = Some(Pending {
            init: Init {
                path: path.clone(),
                start: None,
                paused: false,
                flags: Default::default(),
                loop_name: None,
                offset_ms: 0,
            },
            ctx,
        });
        engine.send(Command::Load { path });
    }

    /// The engine has the new song: save the old session, start and restore the new one.
    fn switch(&mut self, engine: &Engine, Pending { init, ctx }: Pending) {
        if self.song_loaded {
            self.queue_save(engine, false);
        }
        self.song = Some(init.path.clone());
        let warnings = ctx.as_ref().map(|c| c.warnings.join("; "));
        let existed = ctx.as_ref().is_some_and(|c| c.existed);
        let session = ctx.as_ref().map(|c| c.session.clone()).unwrap_or_default();
        let mut nav = std::mem::take(&mut self.view.aux.nav);
        nav.note_opened(&init.path);
        // A song of the playlist starts from its own session (defaults if it has none); a
        // song opened by hand keeps the speed and pitch it was playing at.
        let reset = nav.current.is_some();
        let (speed, pitch) = if reset {
            Default::default()
        } else {
            (self.view.speed, self.view.pitch)
        };
        self.view = new_view(
            if existed { session } else { Session::default() },
            speed,
            pitch,
        );
        self.view.aux.nav = nav;
        self.has_session = ctx.is_some();
        self.auto = Autosave::new();
        if let Some(w) = &self.writer {
            let _ = w.send(Job::Switch(ctx.map(Box::new)));
        }
        if let Some(w) = warnings.filter(|w| !w.is_empty()) {
            self.status = Some(tr!("files-session-warning", "warning" => w));
        }
        self.song_loaded = true;
        self.view.duration = engine.snapshot().duration.map_or(0.0, |d| d.secs());
        if self.view.session != Session::default() || reset {
            // Speed and pitch: `param_commands` updates the view and returns the commands.
            for c in param_commands(&mut self.view) {
                send_counted(engine, &mut self.view, c);
            }
        }
        // Cached stems load off the UI thread; the Stems panel takes the result.
        self.stems_load = Some(crate::stems_panel::start_cached(
            &self.stems,
            &init.path,
            self.view.session.stems.model.clone(),
            engine.snapshot().song,
        ));
        restore(engine, &mut self.view, &init);
        if !self.view.msg.is_empty() {
            self.status = Some(std::mem::take(&mut self.view.msg));
        }
    }

    /// Syncs the view into the session and hands it to the writer.
    fn queue_save(&mut self, _engine: &Engine, manual: bool) {
        if !self.has_session {
            if manual {
                self.status = Some(tr!("files-sessions-off"));
            }
            return;
        }
        if !self.song_loaded {
            return;
        }
        sync(&mut self.view);
        self.view.session.position_s = self.view.pos;
        if let Some(w) = &self.writer {
            let session = Box::new(self.view.session.clone());
            let _ = w.send(Job::Save { session, manual });
        }
    }

    /// The small relink dialog ("Is this the same song?").
    pub fn dialog(&mut self, ctx: &egui::Context, engine: &Engine) {
        let Some(ask) = &self.ask else { return };
        let name = ask
            .path
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
        let mut answer = None;
        egui::Window::new(tr!("dialog-relink-title"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(tr!("dialog-relink-text", "name" => name));
                ui.horizontal(|ui| {
                    if ui.button(tr!("dialog-yes")).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(tr!("dialog-no")).clicked() {
                        answer = Some(false);
                    }
                });
            });
        if let Some(yes) = answer
            && let Some(ask) = self.ask.take()
        {
            let c = if yes { ask.yes } else { ask.no };
            self.commit(engine, ask.path, Some(c));
        }
    }

    /// The File > Open Recent submenu; a click opens the file. Disabled while the list is empty.
    pub fn recent_menu(&self, ui: &mut egui::Ui) {
        ui.add_enabled_ui(!self.recent.is_empty(), |ui| {
            ui.menu_button(tr!("files-open-recent"), |ui| self.recent_items(ui));
        });
    }

    fn recent_items(&self, ui: &mut egui::Ui) {
        {
            for r in &self.recent {
                let name = r.title.clone().unwrap_or_else(|| {
                    Path::new(&r.path)
                        .file_name()
                        .map_or_else(|| r.path.clone(), |n| n.to_string_lossy().into_owned())
                });
                let b = ui.add_enabled(!r.missing, egui::Button::new(name));
                if b.on_hover_text(&r.path).clicked() {
                    self.open(PathBuf::from(&r.path));
                    ui.close();
                }
            }
        }
    }

    /// Saves the open song's session and stops the writer (the window is closing).
    pub fn finish(&mut self) {
        if self.song_loaded && self.has_session {
            sync(&mut self.view);
            self.view.session.position_s = self.view.pos;
            if let Some(w) = &self.writer {
                let session = Box::new(self.view.session.clone());
                let _ = w.send(Job::Save {
                    session,
                    manual: false,
                });
            }
        }
        self.writer = None;
        if let Some(t) = self.writer_thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Files {
    /// The last save also happens when the window goes away without `on_exit`.
    fn drop(&mut self) {
        self.finish();
    }
}

/// The session writer: owns the `SessionCtx` of the open song.
fn writer(store: Store, jobs: mpsc::Receiver<Job>, tx: mpsc::Sender<Msg>, wake: egui::Context) {
    let mut ctx: Option<SessionCtx> = None;
    let send = |m: Msg| {
        let _ = tx.send(m);
        wake.request_repaint();
    };
    while let Ok(job) = jobs.recv() {
        match job {
            Job::Switch(c) => ctx = c.map(|c| *c),
            Job::Refresh => send(Msg::Recent(store.recent().unwrap_or_default())),
            Job::Save { session, manual } => {
                let Some(c) = ctx.as_mut() else { continue };
                match c.save(&session) {
                    Ok(()) => {
                        // The relink and the set-aside happened with this save.
                        (c.relink, c.corrupt, c.existed) = (None, false, true);
                        send(Msg::Saved { manual });
                        send(Msg::Recent(store.recent().unwrap_or_default()));
                    }
                    Err(e) => send(Msg::SaveFailed(e)),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialog_error_is_a_status_message() {
        let err = dialog_msg(Err("no dialog".into()));
        assert!(matches!(err, Some(Msg::Status(m)) if m == "no dialog"));
        assert!(dialog_msg(Ok(None)).is_none());
        assert!(matches!(
            dialog_msg(Ok(Some("/a.wav".into()))),
            Some(Msg::Picked(_))
        ));
    }
}
