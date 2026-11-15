// SPDX-License-Identifier: GPL-3.0-or-later
//! The eframe app: window regions of SPEC-GUI-001 and the engine event pump.

use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::Instant;

use slowdown_control::{PlayheadEstimator, View, WaveSource};
use slowdown_engine::{
    Command, Engine, EngineConfig, Event, Params, PeakPyramid, PlayState, Receiver,
};

use crate::theme::{self, Theme, ThemeChoice};
use crate::waveform::{Gesture, WaveView};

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
    /// What the player knows between frames: the loop as commanded, the estimated playhead.
    view: View,
    head: PlayheadEstimator,
    started: Instant,
    /// Feeds the waveform from the engine's song.
    source: WaveSource,
    shown: Option<Arc<PeakPyramid>>,
    status: String,
    picked: mpsc::Receiver<PathBuf>,
    picker: mpsc::Sender<PathBuf>,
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
        let (picker, picked) = mpsc::channel();
        if let Some(path) = file {
            engine.send(Command::Load { path });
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
            view: {
                let p = Params::default();
                View {
                    state: PlayState::Empty,
                    pos: 0.0,
                    duration: 0.0,
                    speed: p.speed,
                    pitch: p.pitch,
                    a: None,
                    b: None,
                    region: None,
                    looping: false,
                    session: Default::default(),
                    msg: String::new(),
                    aux: Default::default(),
                }
            },
            head: PlayheadEstimator::new(Instant::now()),
            started: Instant::now(),
            source: WaveSource::new(),
            shown: None,
            status: startup.unwrap_or_default(),
            picked,
            picker,
        }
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

    /// The player view (loop, estimated playhead, tempo grid); tests set the grid here.
    pub fn view_mut(&mut self) -> &mut View {
        &mut self.view
    }

    /// `[gui] playhead_offset_ms` (clamped to -500..=500).
    pub fn set_offset_ms(&mut self, ms: i32) {
        self.head.set_offset_ms(ms);
    }

    pub fn play_state(&self) -> PlayState {
        self.play_state
    }

    /// Drains the engine's events; true when anything arrived.
    pub fn pump(&mut self) -> bool {
        let mut any = false;
        while let Ok(ev) = self.events.try_recv() {
            any = true;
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

    fn open_dialog(&self) {
        let tx = self.picker.clone();
        std::thread::spawn(move || {
            if let Some(p) = rfd::FileDialog::new().pick_file() {
                let _ = tx.send(p);
            }
        });
    }

    /// The six regions of SPEC-GUI-001, top to bottom. Empty apart from the header.
    fn regions(&mut self, ui: &mut egui::Ui) {
        let tokens = self.applied.unwrap_or(Theme::Dark).tokens();
        egui::Panel::top("header").show(ui, |ui| {
            ui.horizontal(|ui| {
                if theme::primary_button(ui, "Open").clicked() {
                    self.open_dialog();
                }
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
        while let Ok(path) = self.picked.try_recv() {
            self.engine.send(Command::Load { path });
        }
        if let Some(path) =
            ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()))
        {
            self.engine.send(Command::Load { path });
        }
        // TEMP until M3-09 (gui_map)
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space)) {
            self.engine.send(Command::TogglePlay);
        }
        self.feed(&ctx);
        self.regions(ui);
        if let Some(g) = self.wave.take_gesture() {
            self.apply(g);
        }
        // Repaint continuously only while playing or dragging.
        if self.play_state == PlayState::Playing || self.wave.dragging() {
            ctx.request_repaint();
        }
    }

    /// Per frame: the song's waveform from `WaveSource`, the engine snapshot into the player
    /// view and the playhead estimator, then the estimated playhead and the loop into the
    /// waveform. Without a song the view is left as it is (tests feed it directly).
    fn feed(&mut self, ctx: &egui::Context) {
        self.source.sync(&self.engine);
        if self.source.pcm().is_none() {
            return;
        }
        if let (Some(py), Some(pcm)) = (self.source.pyramid(), self.source.pcm())
            && !self.shown.as_ref().is_some_and(|s| Arc::ptr_eq(s, &py))
        {
            self.wave.set_song(py.clone(), pcm.sample_rate());
            self.shown = Some(py);
        }
        let snap = self.engine.snapshot();
        let now = Instant::now();
        if let Some(d) = snap.duration {
            self.wave.viewport.set_duration(d.secs());
            self.view.duration = d.secs();
        }
        self.view.aux.clock = (now - self.started).as_secs_f64();
        self.view.state = snap.state;
        let region = self.view.region.filter(|_| self.view.looping);
        self.head.feed(
            snap.position.secs(),
            snap.state,
            snap.params.speed.ratio(),
            region.map(|r| (r.a().secs(), r.b().secs())),
            now,
        );
        self.view.take_pos(self.head.at(now));
        self.wave.playhead = self.view.pos;
        self.wave.loop_ab = self.view.region.map(|r| (r.a().secs(), r.b().secs()));
        if self.source.is_filling() {
            ctx.request_repaint(); // the overview fills in while decoding
        }
    }

    /// A finished pointer gesture, through the same `View` as the keys. `[` after a dragged
    /// loop starts a new one (SPEC-LOOP-001 AC2).
    fn apply(&mut self, g: Gesture) {
        self.view.aux.clock = self.started.elapsed().as_secs_f64();
        let v = &mut self.view;
        let cmds = match g {
            Gesture::Click(t) => v.click_seek(t),
            Gesture::NewLoop { from, to, free } => v.drag_loop(from, to, free),
            Gesture::Flag { is_a, to, free } => v.drag_flag(is_a, to, free),
            Gesture::Extend { to, free } => v.extend_loop(to, free),
        };
        for c in cmds {
            v.note_sent(&c);
            self.engine.send(c);
        }
        self.wave.loop_ab = v.region.map(|r| (r.a().secs(), r.b().secs()));
        self.wave.playhead = v.pos;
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
            let mut app = App::new(&cc.egui_ctx, engine, rx, startup, file);
            if let Ok(l) = slowdown_config::load(&Default::default()) {
                app.set_offset_ms(l.config.playhead_offset_ms());
            }
            Ok(Box::new(app))
        }),
    )
}
