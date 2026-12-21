// SPDX-License-Identifier: GPL-3.0-or-later
//! The settings window (SPEC-GUI-015 `[MVP]` items). Every change applies at once and is saved
//! to the config file by a writer thread, so the UI never waits for the disk.
//!
//! DEFERRED: buffer size (the engine does not expose it), switching the output device without
//! a restart, and the offset test click (the engine has no click output outside the count-in).

use std::path::PathBuf;
use std::sync::mpsc;

use lento_config::{Config, Edit, EditValue, write_edits};
use lento_control::{Quality, Tab};

use crate::theme::{ThemeChoice, clamp_scale};

/// One setting changed in the window.
#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Theme(ThemeChoice),
    Scale(f32),
    OffsetMs(i32),
    Quality(Quality),
    CrossfadeMs(f64),
    NudgeMs(u32),
    PreRoll(f64),
    CountIn(u8),
    /// Seconds to go back when playback stops (`[playback] rewind_on_stop`).
    RewindOnStop(f64),
    Device(Option<String>),
    /// Panel state of the window shell (M4-14): saved, applied by `App` itself.
    Sidebar(bool),
    Drawer(bool),
    DrawerTab(Tab),
    /// The trainer strip is shown (`true`) or hidden (M4-30).
    TrainerStrip(bool),
    /// "Don't show again" on the first-run hint (M6-14): saved as `gui.first_run_hint = false`.
    DismissFirstRunHint,
    /// Panel widths in logical px, saved when a resize ends (M7-13).
    SidebarWidth(f32),
    DrawerWidth(f32),
    /// A user EQ preset stored in slot 1..=10 (SPEC-DSP-012 AC2): `[eq.presets.<slot>]`.
    Preset(u8, lento_control::mix::UserPreset),
}

fn open_closed(open: bool) -> EditValue {
    EditValue::Str(if open { "open" } else { "closed" }.into())
}

impl Change {
    /// The config key this change is saved under.
    pub fn edit(&self) -> Edit {
        let (section, key, value) = match self {
            Change::Theme(t) => ("gui", "theme", EditValue::Str(t.name().into())),
            Change::Scale(s) => (
                "gui",
                "ui_scale",
                EditValue::Float((f64::from(*s) * 100.0).round() / 100.0),
            ),
            Change::OffsetMs(ms) => ("gui", "playhead_offset_ms", EditValue::Int(i64::from(*ms))),
            Change::Quality(q) => ("defaults", "quality", EditValue::Str(q.name().into())),
            Change::CrossfadeMs(ms) => ("practice", "crossfade_ms", EditValue::Float(*ms)),
            Change::NudgeMs(ms) => ("practice", "nudge_ms", EditValue::Int(i64::from(*ms))),
            Change::PreRoll(s) => ("practice", "pre_roll", EditValue::Float(*s)),
            Change::CountIn(n) => ("practice", "count_in", EditValue::Int(i64::from(*n))),
            Change::RewindOnStop(s) => ("playback", "rewind_on_stop", EditValue::Float(*s)),
            Change::Sidebar(on) => ("gui", "sidebar", open_closed(*on)),
            Change::Drawer(on) => ("gui", "drawer", open_closed(*on)),
            Change::TrainerStrip(on) => (
                "gui",
                "trainer_strip",
                EditValue::Str(if *on { "shown" } else { "hidden" }.into()),
            ),
            Change::SidebarWidth(w) => (
                "gui",
                "sidebar_width",
                EditValue::Float(f64::from(w.round())),
            ),
            Change::DrawerWidth(w) => (
                "gui",
                "drawer_width",
                EditValue::Float(f64::from(w.round())),
            ),
            Change::DismissFirstRunHint => ("gui", "first_run_hint", EditValue::Bool(false)),
            Change::DrawerTab(t) => ("gui", "drawer_tab", EditValue::Str(t.name().into())),
            Change::Preset(n, p) => {
                let bands: Vec<f64> = p.bands.iter().map(|b| f64::from(*b)).collect();
                return Edit::preset(*n, &p.name, f64::from(p.preamp_db), &bands);
            }
            Change::Device(d) => (
                "audio",
                "device",
                d.clone().map_or(EditValue::Remove, EditValue::Str),
            ),
        };
        Edit::new(section, key, value)
    }
}

/// The window state: the values as shown, and the writer thread.
#[derive(Debug)]
pub struct Settings {
    pub open: bool,
    pub theme: ThemeChoice,
    pub scale: f32,
    pub offset_ms: i32,
    pub quality: Quality,
    pub crossfade_ms: f64,
    pub nudge_ms: u32,
    pub pre_roll: f64,
    pub count_in: u8,
    pub rewind: f64,
    pub device: String,
    writer: Option<mpsc::Sender<Vec<Edit>>>,
    /// Save failures from the writer thread, for the status line.
    errors: Option<mpsc::Receiver<String>>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            open: false,
            theme: ThemeChoice::default(),
            scale: 1.0,
            offset_ms: 0,
            quality: Quality::default(),
            crossfade_ms: 10.0,
            nudge_ms: 10,
            pre_roll: 0.0,
            count_in: 0,
            rewind: 0.0,
            device: String::new(),
            writer: None,
            errors: None,
        }
    }
}

impl Settings {
    /// Saves to `path` from now on, with a thread that writes the edits in order.
    pub fn save_to(&mut self, path: PathBuf) {
        let (tx, rx) = mpsc::channel::<Vec<Edit>>();
        let (etx, erx) = mpsc::channel::<String>();
        let spawned = std::thread::Builder::new()
            .name("settings-writer".into())
            .spawn(move || {
                while let Ok(edits) = rx.recv() {
                    if let Err(e) = write_edits(&path, &edits) {
                        let _ = etx.send(e.to_string());
                    }
                }
            });
        self.writer = spawned.ok().map(|_| tx);
        self.errors = Some(erx);
    }

    /// The last save failure since the previous call, if any.
    pub fn take_error(&mut self) -> Option<String> {
        self.errors.as_ref().and_then(|r| r.try_iter().last())
    }

    /// Takes the values from a loaded config; unset keys keep the defaults.
    pub fn load(&mut self, c: &Config) {
        if let Some(t) = c.gui.theme.as_deref().and_then(ThemeChoice::from_name) {
            self.theme = t;
        }
        if let Some(s) = c.gui.ui_scale {
            self.scale = clamp_scale(s as f32);
        }
        self.offset_ms = c.playhead_offset_ms();
        self.quality = c.file.quality.unwrap_or_default();
        self.crossfade_ms = c.practice.crossfade_ms.unwrap_or(self.crossfade_ms);
        self.nudge_ms = c.practice.nudge_ms.unwrap_or(self.nudge_ms);
        self.pre_roll = c.practice.pre_roll.unwrap_or(self.pre_roll);
        self.count_in = c.practice.count_in.unwrap_or(self.count_in);
        self.rewind = c.playback.rewind_on_stop.unwrap_or(self.rewind);
        self.device = c.file.device.clone().unwrap_or_default();
    }

    /// Queues the changes for the writer thread.
    pub fn persist(&self, changes: &[Change]) {
        if let (Some(tx), false) = (&self.writer, changes.is_empty()) {
            drop(tx.send(changes.iter().map(Change::edit).collect()));
        }
    }

    /// Draws the window when open and returns what changed. Sliders report on release.
    pub fn show(&mut self, ctx: &egui::Context) -> Vec<Change> {
        let mut out = Vec::new();
        let mut open = self.open;
        egui::Window::new(tr!("settings-title"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| self.body(ui, &mut out));
        self.open = open;
        out
    }

    fn body(&mut self, ui: &mut egui::Ui, out: &mut Vec<Change>) {
        ui.heading(tr!("settings-appearance"));
        ui.horizontal(|ui| {
            ui.label(tr!("settings-theme"));
            for (t, name) in [
                (ThemeChoice::System, tr!("settings-theme-system")),
                (ThemeChoice::Dark, tr!("settings-theme-dark")),
                (ThemeChoice::Light, tr!("settings-theme-light")),
                (
                    ThemeChoice::HighContrast,
                    tr!("settings-theme-high-contrast"),
                ),
            ] {
                if ui.selectable_label(self.theme == t, &name).clicked() && self.theme != t {
                    self.theme = t;
                    out.push(Change::Theme(t));
                }
            }
        });
        let mut s = self.scale;
        let r = ui.add(egui::Slider::new(&mut s, 0.75..=2.0).text(tr!("settings-ui-scale")));
        if done(&r) {
            self.scale = clamp_scale(s);
            out.push(Change::Scale(self.scale));
        }
        ui.separator();
        ui.heading(tr!("settings-playback"));
        ui.horizontal(|ui| {
            ui.label(tr!("settings-quality"));
            for (q, name) in [
                (Quality::Best, tr!("settings-quality-best")),
                (Quality::Fast, tr!("settings-quality-fast")),
            ] {
                if ui.selectable_label(self.quality == q, &name).clicked() && self.quality != q {
                    self.quality = q;
                    out.push(Change::Quality(q));
                }
            }
        });
        let mut v = self.crossfade_ms;
        if done(&ui.add(egui::Slider::new(&mut v, 5.0..=20.0).text(tr!("settings-crossfade")))) {
            self.crossfade_ms = v;
            out.push(Change::CrossfadeMs(v));
        }
        let mut v = self.nudge_ms;
        if done(&ui.add(egui::Slider::new(&mut v, 1..=100).text(tr!("settings-nudge")))) {
            self.nudge_ms = v;
            out.push(Change::NudgeMs(v));
        }
        let mut v = self.pre_roll;
        if done(&ui.add(egui::Slider::new(&mut v, 0.0..=10.0).text(tr!("settings-pre-roll")))) {
            self.pre_roll = v;
            out.push(Change::PreRoll(v));
        }
        let mut v = self.count_in;
        if done(&ui.add(egui::Slider::new(&mut v, 0..=8).text(tr!("settings-count-in")))) {
            self.count_in = v;
            out.push(Change::CountIn(v));
        }
        let mut v = self.rewind;
        if done(&ui.add(egui::Slider::new(&mut v, 0.0..=10.0).text(tr!("settings-rewind")))) {
            self.rewind = v;
            out.push(Change::RewindOnStop(v));
        }
        ui.separator();
        ui.heading(tr!("settings-output"));
        ui.horizontal(|ui| {
            let label = ui.label(tr!("settings-device"));
            let r = ui.text_edit_singleline(&mut self.device);
            let r = r.labelled_by(label.id);
            if r.lost_focus() {
                let d = self.device.trim();
                out.push(Change::Device((!d.is_empty()).then(|| d.to_owned())));
            }
        });
        ui.weak(tr!("settings-device-hint"));
        ui.weak(tr!("settings-buffer-hint"));
        ui.horizontal(|ui| {
            ui.label(tr!("settings-offset", "ms" => self.offset_ms));
            for (label, d) in [
                (tr!("settings-offset-minus"), -5),
                (tr!("settings-offset-plus"), 5),
            ] {
                if ui.button(&label).clicked() {
                    self.offset_ms = (self.offset_ms + d).clamp(-500, 500);
                    out.push(Change::OffsetMs(self.offset_ms));
                }
            }
        });
        ui.weak(tr!("settings-offset-hint"));
    }
}

/// A value was committed: released after a drag, or changed by keyboard.
fn done(r: &egui::Response) -> bool {
    r.drag_stopped() || (r.changed() && !r.dragged())
}
