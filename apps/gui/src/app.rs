// SPDX-License-Identifier: GPL-3.0-or-later
//! The eframe app: window regions of SPEC-GUI-001 and the engine event pump.

use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use std::time::Instant;

use lento_control::mix::UserPreset;
use lento_control::{
    Action, Bound, Code, PlayheadEstimator, Shell, Tab, UiAction, View, WaveSource, gui_map,
    gui_ui, plan,
};
use lento_engine::{
    Command, Engine, EngineConfig, Event, LoopSettings, PeakPyramid, PlayState, Receiver,
};

use crate::files::Files;
use crate::settings::{Change, Settings};
use crate::slots::Slots;
use crate::theme::{self, Theme, ThemeChoice};
use crate::transport::{self, StatusInfo};
use crate::waveform::{Gesture, MarkerFlag, WaveView};

pub struct App {
    engine: Engine,
    events: mpsc::Receiver<Event>,
    theme: ThemeChoice,
    /// The theme last applied to the context; visuals are only rebuilt when it changes.
    applied: Option<Theme>,
    scale: f32,
    title: Option<String>,
    play_state: PlayState,
    /// The engine's last loop-settings echo (tests read the settings that reached it).
    loop_echo: Option<LoopSettings>,
    wave: WaveView,
    info: StatusInfo,
    head: PlayheadEstimator,
    /// Feeds the waveform from the engine's song.
    source: WaveSource,
    shown: Option<Arc<PeakPyramid>>,
    status: String,
    /// `status` holds a key's message (cleared by the next key).
    status_from_key: bool,
    files: Files,
    settings: Settings,
    /// UI strings; English until `apply_config` resolves `gui.language` (ADR 0010).
    i18n: std::sync::Arc<lento_control::i18n::I18n>,
    slots: Slots,
    loops: crate::loops_panel::LoopsPanel,
    /// Loop undo and the audition after a nudge (M4-16b).
    undo: lento_control::Undo,
    audition: lento_control::Audition,
    /// The trainer panel and its extras (M4-17).
    trainer_panel: crate::trainer_panel::TrainerPanel,
    driver: lento_control::TrainerDriver,
    export_panel: crate::export_panel::ExportPanel,
    /// The Stems tab (M5-09a).
    stems_panel: crate::stems_panel::StemsPanel,
    /// The first-run hint (M6-14); off until `apply_config` finds it not dismissed.
    first_run: crate::first_run::FirstRun,
    /// The open marker rename prompt: marker id and text.
    renaming: Option<(String, String)>,
    help: bool,
    /// Sidebar and drawer (M4-14); saved to the config when they change.
    shell: Shell,
    /// Side panel widths (sidebar, drawer) as drawn, and as last saved (M7-13).
    widths: [f32; 2],
    saved_widths: [f32; 2],
    /// Stage mode (M4-19): draws the shell closed without changing it.
    stage: lento_control::Stage,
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
        let no_device = startup.is_some();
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
            loop_echo: None,
            wave: WaveView::default(),
            info: StatusInfo {
                device: if no_device {
                    tr!("transport-device-none")
                } else {
                    tr!("transport-device-default")
                },
                ..StatusInfo::default()
            },
            head: PlayheadEstimator::new(Instant::now()),
            source: WaveSource::new(),
            shown: None,
            status: startup.unwrap_or_default(),
            status_from_key: false,
            files,
            settings: Settings::default(),
            i18n: std::sync::Arc::default(),
            slots: Slots::default(),
            loops: Default::default(),
            undo: Default::default(),
            audition: Default::default(),
            trainer_panel: Default::default(),
            export_panel: Default::default(),
            stems_panel: Default::default(),
            driver: Default::default(),
            renaming: None,
            help: false,
            stage: lento_control::Stage::default(),
            shell: Shell::default(),
            widths: [crate::sidebar::WIDTH, crate::drawer::WIDTH],
            saved_widths: [crate::sidebar::WIDTH, crate::drawer::WIDTH],
            first_run: crate::first_run::FirstRun::default(),
        }
    }

    /// Which of the sidebar and drawer are open, and the drawer's tab.
    pub fn shell(&self) -> Shell {
        self.shell
    }

    /// The first-run hint is showing, and its step (0-based).
    pub fn first_run_hint(&self) -> Option<usize> {
        self.first_run.visible().then(|| self.first_run.step())
    }

    /// The sidebar and drawer widths as last drawn (logical px).
    pub fn panel_widths(&self) -> [f32; 2] {
        self.widths
    }

    pub fn set_shell(&mut self, shell: Shell) {
        self.shell = shell;
    }

    /// The `?` overlay is open.
    /// Whether stage mode is on (M4-19).
    pub fn stage_on(&self) -> bool {
        self.stage.on
    }

    pub fn help_open(&self) -> bool {
        self.help
    }

    /// Where per-song sessions and the recent list live (`None`: no sessions).
    pub fn set_session_dir(&mut self, dir: Option<PathBuf>) {
        self.files.set_session_dir(dir);
    }

    /// Where stems are cached, which backend splits and where the models live (tests inject a
    /// fake backend and temporary directories; the defaults are the real ones).
    pub fn set_stems_setup(&mut self, setup: crate::stems_panel::StemsSetup) {
        self.files.stems = setup;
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

    /// Opens the settings window (the header button; Ctrl+, from M3-09).
    pub fn open_settings(&mut self) {
        self.settings.open = true;
    }

    /// Whether the settings window is open.
    pub fn settings_open(&self) -> bool {
        self.settings.open
    }

    /// Applies the config at startup: appearance, offset and the practice defaults; settings
    /// are saved to `path` from then on.
    pub fn apply_config(&mut self, c: &lento_config::Config, path: Option<PathBuf>) {
        self.settings.load(c);
        self.i18n = std::sync::Arc::new(lento_control::i18n::I18n::new(
            lento_control::i18n::resolve_locale_env(c.gui.language.as_deref()),
        ));
        crate::i18n::set(self.i18n.clone());
        // An unknown value keeps the default.
        let open = |v: &Option<String>, d: bool| match v.as_deref() {
            Some("open") => true,
            Some("closed") => false,
            _ => d,
        };
        self.shell = Shell {
            sidebar: open(&c.gui.sidebar, self.shell.sidebar),
            drawer: open(&c.gui.drawer, self.shell.drawer),
            trainer_strip: match c.gui.trainer_strip.as_deref() {
                Some("shown") => true,
                Some("hidden") => false,
                _ => self.shell.trainer_strip,
            },
            tab: c
                .gui
                .drawer_tab
                .as_deref()
                .and_then(Tab::from_name)
                .unwrap_or(self.shell.tab),
        };
        if let Some(w) = c.gui.sidebar_width {
            self.widths[0] = crate::sidebar::clamp_width(w as f32);
        }
        if let Some(w) = c.gui.drawer_width {
            self.widths[1] = crate::drawer::clamp_width(w as f32);
        }
        self.saved_widths = self.widths;
        if c.gui.first_run_hint != Some(false) {
            self.first_run.show_hint();
        }
        if let Some(p) = path {
            self.settings.save_to(p);
        }
        let s = &self.settings;
        let all = [
            Change::Theme(s.theme),
            Change::Scale(s.scale),
            Change::OffsetMs(s.offset_ms),
            Change::CrossfadeMs(s.crossfade_ms),
            Change::PreRoll(s.pre_roll),
            Change::CountIn(s.count_in),
            Change::NudgeMs(s.nudge_ms),
            Change::RewindOnStop(s.rewind),
        ];
        for ch in all.into_iter().chain(c.file.quality.map(Change::Quality)) {
            self.apply_change(&ch);
        }
        // User EQ presets: `[eq.presets.1]` .. `[eq.presets.10]`.
        for (i, slot) in self.files.view.aux.mix.presets.iter_mut().enumerate() {
            *slot = c.eq_preset(&(i + 1).to_string()).map(|p| UserPreset {
                name: p.name,
                bands: p.bands,
                preamp_db: p.preamp_db,
            });
        }
    }

    /// The playhead offset in use, in ms.
    pub fn offset_ms(&self) -> i32 {
        self.head.offset_ms()
    }

    fn apply_change(&mut self, ch: &Change) {
        match ch {
            Change::Theme(t) => self.theme = *t,
            Change::Scale(s) => self.set_scale(*s),
            Change::OffsetMs(ms) => self.head.set_offset_ms(*ms),
            Change::Quality(q) => self.send(Command::SetQuality(*q)),
            Change::CrossfadeMs(ms) => self.send(Command::SetLoopCrossfade(*ms)),
            // The song's "every pass" choice stays; `PlayFromA` reads the view's values.
            Change::PreRoll(secs) => {
                let pr = &mut self.files.view.aux.pr;
                pr.pre_roll = *secs;
                let every_pass = pr.every_pass;
                self.send(Command::SetPreRoll {
                    secs: *secs,
                    every_pass,
                });
            }
            Change::CountIn(beats) => {
                let pr = &mut self.files.view.aux.pr;
                pr.count_in = *beats;
                let every_pass = pr.every_pass;
                self.send(Command::SetCountIn {
                    beats: *beats,
                    every_pass,
                });
            }
            Change::NudgeMs(ms) => self.files.view.aux.nudge_step = f64::from(*ms) / 1000.0,
            Change::RewindOnStop(s) => {
                crate::extras::rewind(&mut self.files.view, &self.engine, *s)
            }
            Change::Device(_)
            | Change::Sidebar(_)
            | Change::Drawer(_)
            | Change::DrawerTab(_)
            | Change::TrainerStrip(_)
            | Change::DismissFirstRunHint
            | Change::SidebarWidth(_)
            | Change::DrawerWidth(_)
            | Change::Preset(..) => {}
        }
    }

    /// An engine command from outside `plan` (settings): through the view, as every command.
    fn send(&mut self, c: Command) {
        self.files.view.aux.clock = self.files.clock();
        self.files.view.note_sent(&c);
        self.engine.send(c);
    }

    /// The song title shown in the header, if a song is loaded.
    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    /// The waveform inputs: song pyramid, playhead, loop, pre-roll and grid.
    pub fn wave_mut(&mut self) -> &mut WaveView {
        &mut self.wave
    }

    /// What the player knows: speed, pitch, loop, playhead (optimistic, see `control::View`).
    pub fn view(&self) -> &View {
        &self.files.view
    }

    /// An export is running in the background (M4-18).
    pub fn export_running(&self) -> bool {
        self.export_panel.running()
    }

    /// The Export tab's options (tests set them directly).
    pub fn export_opts_mut(&mut self) -> &mut lento_control::ExportOpts {
        &mut self.export_panel.opts
    }

    /// The Export tab's last result line.
    pub fn export_status(&self) -> &str {
        &self.export_panel.status
    }

    /// The last loop settings the engine echoed (crossfade, pre-roll, count-in).
    pub fn loop_echo(&self) -> Option<LoopSettings> {
        self.loop_echo
    }

    /// The engine's parameters (rewind, delay, formant) for tests.
    pub fn engine_params(&self) -> lento_engine::Params {
        self.engine.snapshot().params
    }

    /// The stretch quality the engine runs with.
    pub fn engine_quality(&self) -> lento_control::Quality {
        self.engine.snapshot().params.quality
    }

    /// The player view (loop, estimated playhead, tempo grid); tests set the grid here.
    pub fn view_mut(&mut self) -> &mut View {
        &mut self.files.view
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
            self.files.on_event(&self.engine, &ev);
            match ev {
                Event::Loaded { info } => {
                    self.info.rate = Some(info.sample_rate);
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
                Event::LoopChanged(l) => self.loop_echo = Some(l),
                Event::LoopWrapped { .. } => {
                    for c in self.driver.on_wrap(&mut self.files.view) {
                        self.files.view.note_sent(&c);
                        self.engine.send(c);
                    }
                }
                Event::Warning(w) => self.status = crate::errtext::engine_warning(&w),
                Event::Error(e) => self.status = e.to_string(),
                Event::DeviceLost => self.status = tr!("app-device-lost"),
                _ => {}
            }
        }
        any
    }

    /// The six regions of SPEC-GUI-001, top to bottom. Empty apart from the header.
    fn regions(&mut self, ui: &mut egui::Ui) {
        let tokens = self.applied.unwrap_or(Theme::Dark).tokens();
        let screen = ui.ctx().content_rect();
        if self.stage.on {
            return crate::stage::show(
                ui,
                &mut self.files.view,
                &self.engine,
                &mut self.wave,
                &self.status,
                &tokens,
            );
        }
        if let Some(to) = crate::menu::show(ui, &self.files, &self.i18n) {
            self.run(to);
        }
        egui::Panel::top("header").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading(self.title.clone().unwrap_or_else(|| tr!("app-no-song")));
                ui.separator();
                self.slots.show(ui, &mut self.files.view, &self.engine);
            });
        });
        // At 800x480 the bottom sheet takes the room of the overview strip and the status line.
        let sheet = crate::drawer::sheet_open(&self.shell, screen.width());
        if !sheet {
            egui::Panel::top("overview")
                .exact_size(64.0)
                .show(ui, |ui| {
                    let rect = ui.available_rect_before_wrap();
                    self.wave.show_overview(ui, rect, &tokens);
                });
            egui::Panel::bottom("status").show(ui, |ui| {
                ui.horizontal(|ui| {
                    if !self.status.is_empty() {
                        ui.weak(&self.status);
                    }
                    let q = self.engine.snapshot().params.quality;
                    ui.weak(transport::status_text(&self.info, q));
                });
            });
        }
        egui::Panel::bottom("practice")
            .resizable(false)
            .show(ui, |ui| {
                crate::value::show_practice(ui, &mut self.files.view, &self.engine, &tokens);
            });
        // The trainer strip gives its room to the waveform while the sheet is open (it has
        // its own tab there).
        if !sheet && self.shell.trainer_strip {
            egui::Panel::bottom("trainer")
                .exact_size(52.0)
                .show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        crate::trainer::show(
                            ui,
                            &mut self.files.view,
                            &self.engine,
                            &tokens,
                            &mut self.driver,
                        );
                    });
                });
        }
        egui::Panel::bottom("transport")
            .exact_size(64.0)
            .show(ui, |ui| {
                transport::show_deck(ui, &mut self.files.view, &self.engine, &tokens);
            });
        if self.shell.sidebar {
            self.widths[0] = crate::sidebar::show(ui, &mut self.files, self.widths[0]);
        }
        let mut panels = crate::drawer::Panels {
            view: &mut self.files.view,
            engine: &self.engine,
            tokens: &tokens,
            loops: &mut self.loops,
            undo: &mut self.undo,
            trainer: &mut self.trainer_panel,
            driver: &mut self.driver,
            export: &mut self.export_panel,
            stems: &mut self.stems_panel,
            stems_setup: &self.files.stems,
            song: self.files.song.as_deref(),
        };
        if let Some(w) = crate::drawer::show(
            ui,
            &mut self.shell,
            screen.width(),
            self.widths[1],
            &mut panels,
        ) {
            self.widths[1] = w;
        }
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
        self.export_panel.poll();
        if self.export_panel.running() {
            // Done or Failed must show even when the drawer is closed.
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        let theme = self.theme.resolve(ctx.system_theme());
        if self.applied != Some(theme) {
            theme.apply(&ctx);
            self.applied = Some(theme);
        }
        if ctx.zoom_factor() != self.scale {
            ctx.set_zoom_factor(self.scale);
        }
        self.files.handle_input(&ctx);
        self.files.tick(&self.engine);
        if std::mem::take(&mut self.files.batch_request) {
            let tracks = (self.files.view.aux.nav.list.tracks.iter())
                .filter(|t| !t.missing)
                .map(|t| t.path.clone().into())
                .collect();
            let (st, open) = (self.files.store.clone(), self.files.song.as_deref());
            self.export_panel
                .start_batch(&self.files.view, tracks, st, open);
            self.shell.show_tab(lento_control::Tab::Export);
        }
        if let Some(s) = self.files.take_status() {
            self.status = s;
        }
        self.files.dialog(&ctx, &self.engine);
        let changes = self.settings.show(&ctx);
        for ch in &changes {
            self.apply_change(ch);
        }
        self.settings.persist(&changes);
        self.save_presets();
        if let Some(e) = self.settings.take_error() {
            self.status = tr!("app-settings-not-saved", "error" => e);
        }
        self.slots.prompts(&ctx, &mut self.files.view);
        self.marker_prompt(&ctx);
        self.wave
            .set_markers(self.files.view.session.markers.iter().map(|m| MarkerFlag {
                id: m.id.clone(),
                t: m.t,
                label: m.label.clone(),
            }));
        self.wave.named_loops.clear();
        self.wave.named_loops.extend(
            self.files
                .view
                .session
                .loops
                .iter()
                .map(|l| (l.id.clone(), l.a, l.b)),
        );
        let shell = self.shell;
        self.keys(&ctx);
        self.feed(&ctx);
        self.loop_edits();
        let pending = self.files.stems_load.take();
        self.stems_panel.tick(
            &ctx,
            &mut self.files.view,
            &self.engine,
            pending,
            self.files.song.as_deref(),
            &self.files.stems,
        );
        if let Some(s) = self.stems_panel.take_status() {
            self.status = s;
        }
        self.regions(ui);
        let change = (!self.stage.on)
            .then(|| self.first_run.show(&ctx))
            .flatten();
        if let Some(ch) = change {
            self.settings.persist(&[ch]);
        }
        self.save_shell(shell, ctx.input(|i| i.pointer.any_down()));
        if let Some(g) = self.wave.take_gesture() {
            self.apply(g);
        }
        // Repaint continuously only while playing or dragging.
        if self.play_state == PlayState::Playing || self.wave.dragging() {
            ctx.request_repaint();
        }
    }

    /// Shortcuts (SPEC-GUI-020): egui key presses through `control::gui_map`/`gui_ui`.
    fn keys(&mut self, ctx: &egui::Context) {
        // Esc leaves stage mode only when no overlay or prompt wants it.
        let esc_free = self.stage.on
            && !self.help
            && !self.settings.open
            && self.renaming.is_none()
            && self.files.view.aux.prompt.is_none();
        if self.help && !crate::keys::help_window(ctx) {
            self.help = false;
        }
        let keys = crate::keys::take(ctx, |k| {
            (k.code != Code::Esc || esc_free) && (gui_map(k).is_some() || gui_ui(k).is_some())
        });
        for k in keys {
            if let Some(a) = gui_map(k) {
                self.run(Bound::Act(a));
            } else if let Some(u) = gui_ui(k) {
                self.run(Bound::Ui(u));
            }
        }
    }

    /// Runs what a key or a menu entry is bound to.
    fn run(&mut self, to: Bound) {
        match to {
            Bound::Act(Action::ToggleTrainer) => {
                let v = &mut self.files.view;
                v.msg.clear();
                let c = self.driver.toggle(v);
                for c in c {
                    self.send(c);
                }
                self.status = self.files.view.msg.clone();
            }
            Bound::Act(a) => {
                self.files.view.aux.clock = self.files.clock();
                let v = &mut self.files.view;
                v.msg.clear();
                // As in the terminal player: the session may change, and a key may move the loop.
                (v.aux.dirty, v.aux.keyed) = (true, true);
                let before = v.region.map(|r| (r.a().secs(), r.b().secs()));
                let p = plan(v, a);
                for c in p.commands {
                    v.note_sent(&c);
                    self.engine.send(c);
                }
                // A nudge (arrows or Ctrl+arrows on a selected edge) auditions the moved point.
                if matches!(a, Action::Seek(_) | Action::NudgeFine(_)) {
                    let after = v.region.map(|r| (r.a().secs(), r.b().secs()));
                    if let Some(pt) = lento_control::loop_edit::moved_point(before, after) {
                        for c in self.audition.start(v, pt) {
                            v.note_sent(&c);
                            self.engine.send(c);
                        }
                    }
                }
                if let Some(c) = v.sync_grid() {
                    self.engine.send(c);
                }
                // A key's message replaces the last one; the next key clears it again.
                if !v.msg.is_empty() {
                    self.status = v.msg.clone();
                    self.status_from_key = true;
                } else if std::mem::take(&mut self.status_from_key) {
                    self.status.clear();
                }
            }
            Bound::Ui(u) => self.ui_action(u),
        }
    }

    /// Saves the user EQ presets stored by a key or the panel since the last frame.
    fn save_presets(&mut self) {
        let stored = self.files.view.aux.mix.take_stored();
        let changes: Vec<Change> = stored
            .into_iter()
            .map(|(n, p)| Change::Preset(n, p))
            .collect();
        self.settings.persist(&changes);
    }

    /// Saves the panel state when it differs from `before`.
    fn save_shell(&mut self, before: Shell, pointer_down: bool) {
        let s = self.shell;
        let mut changes = Vec::new();
        if s.sidebar != before.sidebar {
            changes.push(Change::Sidebar(s.sidebar));
        }
        if s.drawer != before.drawer {
            changes.push(Change::Drawer(s.drawer));
        }
        if s.tab != before.tab {
            changes.push(Change::DrawerTab(s.tab));
        }
        if s.trainer_strip != before.trainer_strip {
            changes.push(Change::TrainerStrip(s.trainer_strip));
        }
        // Widths are saved when the drag ends, not every frame.
        if !pointer_down {
            if self.widths[0] != self.saved_widths[0] {
                changes.push(Change::SidebarWidth(self.widths[0]));
                self.saved_widths[0] = self.widths[0];
            }
            if self.widths[1] != self.saved_widths[1] {
                changes.push(Change::DrawerWidth(self.widths[1]));
                self.saved_widths[1] = self.widths[1];
            }
        }
        self.settings.persist(&changes);
    }

    fn ui_action(&mut self, u: UiAction) {
        let vp = &mut self.wave.viewport;
        match u {
            UiAction::Open => self.files.open_dialog(),
            UiAction::Save => self.files.save_now(&self.engine),
            UiAction::Settings => self.open_settings(),
            UiAction::Help => self.help = !self.help,
            UiAction::ToggleSidebar if !self.stage.on => self.shell.toggle_sidebar(),
            UiAction::ToggleDrawer if !self.stage.on => self.shell.toggle_drawer(),
            UiAction::ToggleTrainerStrip if !self.stage.on => self.shell.toggle_trainer_strip(),
            UiAction::ToggleSidebar | UiAction::ToggleDrawer | UiAction::ToggleTrainerStrip => {}
            UiAction::ToggleStage => self.stage.toggle(),
            UiAction::LeaveStage => {
                self.stage.leave();
            }
            UiAction::Export => self.shell.show_tab(lento_control::Tab::Export),
            UiAction::TrainerConfirm => self.driver.confirm(&mut self.files.view),
            UiAction::Undo => {
                let c = self.undo.undo(&mut self.files.view);
                for c in c {
                    self.send(c);
                }
            }
            UiAction::Redo => {
                let c = self.undo.redo(&mut self.files.view);
                for c in c {
                    self.send(c);
                }
            }
            UiAction::ToggleFollow => vp.toggle_follow(),
            UiAction::ZoomIn => vp.zoom_at(vp.x_at(self.wave.playhead), 0.8),
            UiAction::ZoomOut => vp.zoom_at(vp.x_at(self.wave.playhead), 1.25),
            UiAction::ZoomSong => vp.zoom_to_song(),
            UiAction::ZoomLoop => match self.files.view.region {
                Some(r) => vp.zoom_to_loop(r.a().secs(), r.b().secs()),
                None => vp.zoom_to_song(),
            },
        }
    }

    /// Per frame: loop undo steps, and the end of an audition (M4-16b).
    fn loop_edits(&mut self) {
        self.undo
            .observe(&self.files.view, self.engine.snapshot().song);
        self.files.view.aux.clock = self.files.clock();
        for c in self.audition.tick(&mut self.files.view) {
            self.send(c);
        }
        for c in self.driver.observe(&mut self.files.view) {
            self.send(c);
        }
        // One chime per target reached (TRAIN-002 AC4); the setting is checked by the driver.
        while self.driver.take_chime() {
            self.send(lento_control::trainer_ui::chime());
        }
    }

    /// An edge dragged to `t`, snapped to a marker or a zero crossing within 8 px when no
    /// tempo grid snaps it (SPEC-GUI-010 AC5, M4-16b).
    fn snap_edge(&self, t: f64) -> f64 {
        let v = &self.files.view;
        if v.grid_snaps() {
            return t;
        }
        let tol = 8.0 * self.wave.viewport.secs_per_px();
        let mut window = Vec::new();
        let mut from = 0.0;
        let mut rate = 1.0;
        if let Some(pcm) = self.source.pcm() {
            rate = f64::from(pcm.sample_rate());
            let ch = usize::from(pcm.channels().max(1));
            // Centred on `t` and capped, so a far zoom-out still looks on both sides.
            let half = tol.min(f64::from(1u32 << 17) / rate);
            from = (t - half).max(0.0);
            let n = (2.0 * half * rate) as usize + 2;
            let mut buf = vec![0.0f32; n * ch];
            let got = pcm.read(pcm.frame_at(from), &mut buf);
            window = buf.chunks(ch).take(got).map(|f| f[0]).collect();
        }
        v.snap_edge(t, tol, Some((&window, from, rate)))
    }

    /// Per frame: the song's waveform from `WaveSource`, the engine snapshot into the player
    /// view and the playhead estimator, then the estimated playhead and the loop into the
    /// waveform. Without a song the view is left as it is (tests feed it directly).
    fn feed(&mut self, ctx: &egui::Context) {
        let snap = self.engine.snapshot();
        let clock = self.files.clock();
        let v = &mut self.files.view;
        v.aux.clock = clock;
        v.state = snap.state;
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
        let now = Instant::now();
        if let Some(d) = snap.duration {
            self.wave.viewport.set_duration(d.secs());
            self.files.view.duration = d.secs();
        }
        let region = self.files.view.region.filter(|_| self.files.view.looping);
        self.head.feed(
            snap.position.secs(),
            snap.state,
            snap.params.speed.ratio(),
            region.map(|r| (r.a().secs(), r.b().secs())),
            now,
        );
        self.files.view.take_pos(self.head.at(now));
        self.wave.playhead = self.files.view.pos;
        self.wave.loop_ab = self.files.view.region.map(|r| (r.a().secs(), r.b().secs()));
        self.wave.looping = self.files.view.looping;
        if self.source.is_filling() {
            ctx.request_repaint(); // the overview fills in while decoding
        }
    }

    /// The marker rename prompt (double-click or the context menu).
    fn marker_prompt(&mut self, ctx: &egui::Context) {
        if let Some((id, text)) = &mut self.renaming {
            // The marker went away (deleted by a key) while the prompt was open.
            if self.files.view.marker_label(id).is_none() {
                self.renaming = None;
                return;
            }
            match crate::slots::name_prompt(ctx, &tr!("app-rename-marker"), text) {
                Some(true) => {
                    self.files.view.rename_marker_id(id, text);
                    self.renaming = None;
                }
                Some(false) => self.renaming = None,
                None => {}
            }
        }
    }

    /// A finished pointer gesture, through the same `View` as the keys. `[` after a dragged
    /// loop starts a new one (SPEC-LOOP-001 AC2).
    fn apply(&mut self, g: Gesture) {
        self.files.view.aux.clock = self.files.clock();
        if g == Gesture::ToggleLoop {
            crate::transport::dispatch(&mut self.files.view, &self.engine, Action::ToggleLoop);
            self.wave.looping = self.files.view.looping;
            return;
        }
        // Ctrl (free) turns snapping off.
        let g = match g {
            Gesture::NewLoop {
                from,
                to,
                free: false,
            } => Gesture::NewLoop {
                from: self.snap_edge(from),
                to: self.snap_edge(to),
                free: false,
            },
            Gesture::Flag {
                is_a,
                to,
                free: false,
            } => Gesture::Flag {
                is_a,
                to: self.snap_edge(to),
                free: false,
            },
            Gesture::Extend { to, free: false } => Gesture::Extend {
                to: self.snap_edge(to),
                free: false,
            },
            g => g,
        };
        let v = &mut self.files.view;
        (v.aux.dirty, v.aux.keyed) = (true, true); // a drag or flag move is the user's loop
        let cmds = match g {
            Gesture::MarkerMove { id, to } => {
                v.move_marker_id(&id, to);
                vec![]
            }
            Gesture::MarkerRename(id) => {
                if let Some(label) = v.marker_label(&id) {
                    self.renaming = Some((id, label));
                }
                vec![]
            }
            Gesture::MarkerDelete(id) => {
                v.delete_marker_id(&id);
                vec![]
            }
            Gesture::ToggleLoop => vec![], // handled above
            Gesture::Click(t) => v.click_seek(t),
            Gesture::RecallLoop(id) => v.recall_loop_id(&id),
            Gesture::NewLoop { from, to, free } => v.drag_loop(from, to, free),
            Gesture::Flag { is_a, to, free } => v.drag_flag(is_a, to, free),
            Gesture::Extend { to, free } => v.extend_loop(to, free),
        };
        for c in cmds {
            v.note_sent(&c);
            self.engine.send(c);
        }
        self.wave.loop_ab = v.region.map(|r| (r.a().secs(), r.b().secs()));
        self.wave.looping = v.looping;
        self.wave.playhead = v.pos;
    }
}

/// Opens the window. Falls back to the null engine (no sound) when no audio device opens.
pub fn run(file: Option<PathBuf>) -> eframe::Result {
    let opts = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 720.0])
            .with_title("Lento")
            .with_app_id("io.github.erik_sundin_git.Lento"), // = the .desktop id (Wayland app_id, X11 class)
        ..Default::default()
    };
    eframe::run_native(
        "lento",
        opts,
        Box::new(move |cc| {
            let cfg = EngineConfig::default();
            // Blocking, but before the first frame; the language is needed for the messages below.
            let loaded = lento_config::load(&lento_config::Overrides::default()).ok();
            crate::i18n::set(Arc::new(lento_control::i18n::I18n::new(
                lento_control::i18n::resolve_locale_env(
                    loaded
                        .as_ref()
                        .and_then(|l| l.config.gui.language.as_deref()),
                ),
            )));
            let (engine, rx, startup) = match Engine::live(cfg.clone(), None) {
                Ok((e, r)) => (e, r, None),
                Err(err) => {
                    let (e, r) = Engine::new(cfg)?;
                    (e, r, Some(tr!("app-no-device", "error" => err)))
                }
            };
            let mut app = App::new(&cc.egui_ctx, engine, rx, startup, None);
            if let Some(l) = &loaded {
                let path = l.config.source.clone();
                let path = path.or_else(|| lento_config::Paths::system().map(|p| p.config_file));
                app.apply_config(&l.config, path);
            }
            app.set_session_dir(loaded.map(|l| l.config.session_dir));
            if let Some(f) = file {
                app.open_file(f);
            }
            Ok(Box::new(app))
        }),
    )
}
