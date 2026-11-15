// SPDX-License-Identifier: GPL-3.0-or-later
//! The eframe app: window regions of SPEC-GUI-001 and the engine event pump.

use std::path::PathBuf;
use std::sync::{Arc, mpsc};

use slowdown_control::WaveSource;
use slowdown_engine::{Command, Engine, EngineConfig, Event, PeakPyramid, PlayState, Receiver};

use crate::files::Files;
use crate::theme::{self, Theme, ThemeChoice};
use crate::waveform::WaveView;

pub struct App {
    engine: Engine,
    events: mpsc::Receiver<Event>,
    theme: ThemeChoice,
    /// The theme last applied to the context; visuals are only rebuilt when it changes.
    applied: Option<Theme>,
    scale: f32,
    title: Option<String>,
    play_state: PlayState,
    wave: WaveView,
    /// TEMP (owner try-out, 2026-11-15): feeds the waveform until M3-06b/08a wire it properly.
    source: WaveSource,
    shown: Option<Arc<PeakPyramid>>,
    status: String,
    files: Files,
}

impl std::fmt::Debug for App {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("App")
            .field("title", &self.title)
            .field("play_state", &self.play_state)
            .finish_non_exhaustive()
    }
}

impl App {
    /// `events` is the engine's receiver. A forwarder thread wakes `ctx` for each event, so
    /// an idle window never repaints on its own. `startup` is a status message (for
    /// example "no audio device"); `file` is loaded at once.
    pub fn new(
        ctx: &egui::Context,
        engine: Engine,
        events: Receiver<Event>,
        startup: Option<String>,
        file: Option<PathBuf>,
    ) -> Self {
        let (tx, rx) = mpsc::channel();
        let wake = ctx.clone();
        std::thread::spawn(move || {
            while let Ok(ev) = events.recv() {
                if tx.send(ev).is_err() {
                    break;
                }
                wake.request_repaint();
            }
        });
        let files = Files::new(ctx.clone());
        if let Some(path) = file {
            files.open(path);
        }
        Self {
            engine,
            events: rx,
            theme: ThemeChoice::default(),
            applied: None,
            scale: 1.0,
            title: None,
            play_state: PlayState::Empty,
            wave: WaveView::default(),
            source: WaveSource::new(),
            shown: None,
            status: startup.unwrap_or_default(),
            files,
        }
    }

    /// Where per-song sessions and the recent list live (`None`: no sessions).
    pub fn set_session_dir(&mut self, dir: Option<PathBuf>) {
        self.files.set_session_dir(dir);
    }

    /// Opens a song: its session is looked up and restored (SPEC-GUI-012).
    pub fn open_file(&self, path: PathBuf) {
        self.files.open(path);
    }

    /// The open/recent/session state (read-only).
    pub fn files(&self) -> &Files {
        &self.files
    }

    pub fn set_theme(&mut self, choice: ThemeChoice) {
        self.theme = choice;
    }

    pub fn set_scale(&mut self, scale: f32) {
        self.scale = theme::clamp_scale(scale);
    }

    /// The song title shown in the header, if a song is loaded.
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// The waveform inputs: song pyramid, playhead, loop, pre-roll and grid.
    pub fn wave_mut(&mut self) -> &mut WaveView {
        &mut self.wave
    }

    pub fn play_state(&self) -> PlayState {
        self.play_state
    }

    /// Drains the engine's events; true when anything arrived.
    pub fn pump(&mut self) -> bool {
        let mut any = false;
        while let Ok(ev) = self.events.try_recv() {
            any = true;
            self.files.on_event(&self.engine, &ev);
            match ev {
                Event::Loaded { info } => {
                    self.title = Some(info.title.clone().unwrap_or_else(|| {
                        info.path
                            .file_name()
                            .map(|n| n.to_string_lossy().into_owned())
                            .unwrap_or_default()
                    }));
                    self.status.clear();
                }
                Event::StateChanged(s) => {
                    if s == PlayState::Playing {
                        self.wave.viewport.on_play();
                    }
                    self.play_state = s;
                }
                Event::Warning(w) => self.status = format!("{w:?}"),
                Event::Error(e) => self.status = e.to_string(),
                Event::DeviceLost => self.status = "Audio device lost".into(),
                _ => {}
            }
        }
        any
    }

    /// The six regions of SPEC-GUI-001, top to bottom. Empty apart from the header.
    fn regions(&mut self, ui: &mut egui::Ui) {
        let tokens = self.applied.unwrap_or(Theme::Dark).tokens();
        egui::Panel::top("header").show(ui, |ui| {
            ui.horizontal(|ui| {
                if theme::primary_button(ui, "Open").clicked() {
                    self.files.open_dialog();
                }
                self.files.recent_menu(ui);
                ui.heading(self.title.as_deref().unwrap_or("No song"));
            });
        });
        egui::Panel::top("overview")
            .exact_size(64.0)
            .show(ui, |ui| {
                let rect = ui.available_rect_before_wrap();
                self.wave.show_overview(ui, rect, &tokens);
            });
        egui::Panel::bottom("status").show(ui, |ui| {
            ui.weak(&self.status);
        });
        egui::Panel::bottom("practice")
            .exact_size(64.0)
            .show(ui, |_| {});
        egui::Panel::bottom("transport")
            .exact_size(64.0)
            .show(ui, |_| {});
        egui::CentralPanel::default().show(ui, |ui| {
            let rect = ui.available_rect_before_wrap();
            self.wave.show_detail(ui, rect, &tokens);
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }

    fn on_exit(&mut self) {
        self.files.finish();
    }
}

impl App {
    /// One frame: pump events, apply theme and scale, draw the regions.
    pub fn show(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        self.pump();
        let theme = self.theme.resolve(ctx.system_theme());
        if self.applied != Some(theme) {
            theme.apply(&ctx);
            self.applied = Some(theme);
        }
        if ctx.zoom_factor() != self.scale {
            ctx.set_zoom_factor(self.scale);
        }
        self.files.handle_input(&ctx, &self.engine);
        self.files.tick(&self.engine);
        if let Some(s) = self.files.take_status() {
            self.status = s;
        }
        self.files.dialog(&ctx, &self.engine);
        self.temp_wire(&ctx);
        self.regions(ui);
        // Repaint continuously only while playing (dragging joins in M3-06b).
        if self.play_state == PlayState::Playing {
            ctx.request_repaint();
        }
    }

    /// TEMP (owner try-out, 2026-11-15), replaced by M3-06b/08a: the song's waveform from
    /// `WaveSource`, the playhead from the engine snapshot, and Space toggles play (consumed
    /// before the panels draw, so a focused button never takes it).
    fn temp_wire(&mut self, ctx: &egui::Context) {
        // Space works with or without a song (the engine ignores it when empty).
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space)) {
            self.engine.send(Command::TogglePlay);
        }
        self.source.sync(&self.engine);
        if self.source.pcm().is_none() {
            return; // no song: leave the view as it is (tests feed it directly)
        }
        if let (Some(py), Some(pcm)) = (self.source.pyramid(), self.source.pcm())
            && !self.shown.as_ref().is_some_and(|s| Arc::ptr_eq(s, &py))
        {
            self.wave.set_song(py.clone(), pcm.sample_rate());
            self.shown = Some(py);
        }
        let snap = self.engine.snapshot();
        if let Some(d) = snap.duration {
            self.wave.viewport.set_duration(d.secs());
        }
        self.wave.playhead = snap.position.secs();
        if self.source.is_filling() {
            ctx.request_repaint(); // the overview fills in while decoding
        }
    }
}

/// Opens the window. Falls back to the null engine (no sound) when no audio device opens.
pub fn run(file: Option<PathBuf>) -> eframe::Result {
    let opts = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 720.0])
            .with_title("slowdown"),
        ..Default::default()
    };
    eframe::run_native(
        "slowdown",
        opts,
        Box::new(move |cc| {
            let cfg = EngineConfig::default();
            let (engine, rx, startup) = match Engine::live(cfg.clone(), None) {
                Ok((e, r)) => (e, r, None),
                Err(err) => {
                    let (e, r) = Engine::new(cfg)?;
                    (
                        e,
                        r,
                        Some(format!("No audio device ({err}); playing silently")),
                    )
                }
            };
            let mut app = App::new(&cc.egui_ctx, engine, rx, startup, None);
            let loaded = slowdown_config::load(&slowdown_config::Overrides::default());
            app.set_session_dir(loaded.ok().map(|l| l.config.session_dir));
            if let Some(f) = file {
                app.open_file(f);
            }
            Ok(Box::new(app))
        }),
    )
}
