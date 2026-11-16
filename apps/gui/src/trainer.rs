// SPDX-License-Identifier: GPL-3.0-or-later
//! The speed trainer in the practice row (M3-15b; SPEC-TRAIN-001, SPEC-GUI-001 AC1).
//!
//! One toggle with a one-line summary and a thin progress bar; a small popover edits start,
//! target, step and every. Starting and stopping go through `Action::ToggleTrainer`, so the
//! rule "needs a loop" is the planner's, as in the terminal.

use slowdown_control::train::Pr;
use slowdown_control::{Action, Speed, View};
use slowdown_engine::Engine;

use crate::theme::{MIN_CONTROL, Tokens};
use crate::transport::dispatch;

/// `60 -> 100 %, +5 every 2` (and `, pass 3` while running).
pub fn summary(pr: &Pr) -> String {
    // While running, the settings the engine runs; edits apply at the next start.
    let running = pr.progress.filter(|p| p.running);
    let t = running.as_ref().map_or(&pr.trainer, |p| &p.settings);
    let mut s = format!(
        "{:.0} -> {:.0} %, +{} every {}",
        t.start.percent(),
        t.target.percent(),
        t.step,
        t.every
    );
    if let Some(p) = running {
        s += &format!(", pass {}", p.passes + 1);
    }
    s
}

/// The toggle, summary, progress bar and settings popover.
pub fn show(ui: &mut egui::Ui, view: &mut View, engine: &Engine, t: &Tokens) {
    let running = view.aux.pr.running();
    let mut b = egui::Button::new(egui::RichText::new("Trainer").color(if running {
        t.on_accent
    } else {
        t.text
    }))
    .min_size(egui::Vec2::splat(MIN_CONTROL));
    if running {
        b = b.fill(t.accent);
    }
    let r = ui
        .add_enabled(running || view.region.is_some(), b)
        .on_disabled_hover_text("the trainer needs a loop: set A and B first");
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Trainer".to_string()));
    if r.clicked() {
        dispatch(view, engine, Action::ToggleTrainer);
    }
    ui.weak(summary(&view.aux.pr));
    if let Some(p) = view.aux.pr.progress.filter(|p| p.running) {
        ui.add(
            egui::ProgressBar::new(p.progress.clamp(0.0, 1.0))
                .desired_width(60.0)
                .desired_height(4.0)
                .fill(t.accent),
        );
    }
    ui.menu_button("Trainer settings", |ui| settings(ui, view));
}

fn settings(ui: &mut egui::Ui, view: &mut View) {
    let mut s = view.aux.pr.trainer;
    let (mut start, mut target) = (s.start.percent(), s.target.percent());
    let mut changed = false;
    egui::Grid::new("trainer-settings").show(ui, |ui| {
        ui.label("Start");
        changed |= ui
            .add(
                egui::DragValue::new(&mut start)
                    .range(20.0..=200.0)
                    .suffix(" %"),
            )
            .changed();
        ui.end_row();
        ui.label("Target");
        changed |= ui
            .add(
                egui::DragValue::new(&mut target)
                    .range(20.0..=200.0)
                    .suffix(" %"),
            )
            .changed();
        ui.end_row();
        ui.label("Step");
        changed |= ui
            .add(
                egui::DragValue::new(&mut s.step)
                    .range(0.1..=50.0)
                    .suffix(" %"),
            )
            .changed();
        ui.end_row();
        ui.label("Every");
        changed |= ui
            .add(
                egui::DragValue::new(&mut s.every)
                    .range(1..=99)
                    .suffix(" passes"),
            )
            .changed();
        ui.end_row();
    });
    if changed {
        s.start = Speed::from_percent(start).value;
        s.target = Speed::from_percent(target).value;
        view.aux.pr.trainer = s;
        view.aux.dirty = true;
    }
    if view.aux.pr.running() {
        ui.weak("applies at the next start");
    }
}
