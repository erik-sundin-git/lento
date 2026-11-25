// SPDX-License-Identifier: GPL-3.0-or-later
//! The Trainer tab of the drawer (M4-17; SPEC-GUI-014, SPEC-TRAIN-001 AC5, SPEC-TRAIN-002):
//! start, target, step and every N, Start and Reset, what happens at the target, the manual
//! gate (`Ctrl+Enter`), resuming from a loop's saved speed, the personal best and the chime
//! setting. The logic is `control::trainer_ui`; this file only draws.

use lento_control::{AtTarget, Speed, TrainerDriver, View};
use lento_engine::Engine;

use crate::theme::{MIN_CONTROL, Tokens};
use crate::transport::send_all;

/// Nothing to remember between frames: the settings live in the view's `Pr` and the driver.
#[derive(Debug, Default)]
pub struct TrainerPanel;

fn button(text: &str) -> egui::Button<'_> {
    egui::Button::new(text).min_size(egui::Vec2::splat(MIN_CONTROL))
}

impl TrainerPanel {
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        view: &mut View,
        engine: &Engine,
        driver: &mut TrainerDriver,
        t: &Tokens,
    ) {
        let running = driver.running(view);
        ui.horizontal_wrapped(|ui| {
            let label = if running {
                "Stop trainer"
            } else {
                "Start trainer"
            };
            let b = ui
                .add_enabled(running || view.region.is_some(), button(label))
                .on_disabled_hover_text("the trainer needs a loop: set A and B first");
            if b.clicked() {
                let c = driver.toggle(view);
                send_all(view, engine, c);
            }
            if ui.add(button("Reset trainer")).clicked() {
                let c = driver.reset(view);
                send_all(view, engine, c);
            }
            if driver.gate_speed().is_some()
                && ui
                    .add(button("Clean pass").selected(driver.confirmed()))
                    .on_hover_text("Ctrl+Enter")
                    .clicked()
            {
                driver.confirm(view);
            }
        });
        status(ui, view, driver, t);
        ui.separator();
        settings(ui, view, running);
        ui.separator();
        options(ui, view, driver);
    }
}

/// Where the ramp is, and the active loop's best.
fn status(ui: &mut egui::Ui, view: &View, driver: &TrainerDriver, t: &Tokens) {
    if let Some(sp) = driver.gate_speed() {
        ui.colored_label(
            t.accent,
            format!("Gate at {sp:.1} %: confirm a clean pass to step up"),
        );
    } else if let Some(p) = view.aux.pr.progress.filter(|p| p.running) {
        ui.colored_label(
            t.accent,
            format!(
                "{:.1} %, pass {}/{}",
                p.speed.percent(),
                p.pass_in_step,
                p.settings.every
            ),
        );
        ui.add(
            egui::ProgressBar::new(p.progress.clamp(0.0, 1.0))
                .desired_height(6.0)
                .fill(t.accent),
        );
    } else {
        ui.weak("Not running");
    }
    let active = view.session.active_loop.as_deref();
    if let Some(l) = view
        .session
        .loops
        .iter()
        .find(|l| Some(l.id.as_str()) == active)
    {
        let text = crate::loops_panel::progress_text(l.trainer_reached, l.personal_best);
        if !text.is_empty() {
            ui.label(format!("{}: {text}", l.name));
        }
    }
}

fn settings(ui: &mut egui::Ui, view: &mut View, running: bool) {
    let mut s = view.aux.pr.trainer;
    let (mut start, mut target) = (s.start.percent(), s.target.percent());
    let mut changed = false;
    let size = egui::vec2(96.0, MIN_CONTROL);
    egui::Grid::new("trainer-settings").show(ui, |ui| {
        ui.label("Start");
        let r = ui.add_sized(
            size,
            egui::DragValue::new(&mut start)
                .range(20.0..=200.0)
                .suffix(" %"),
        );
        changed |= r.changed();
        ui.end_row();
        ui.label("Target");
        let r = ui.add_sized(
            size,
            egui::DragValue::new(&mut target)
                .range(20.0..=200.0)
                .suffix(" %"),
        );
        changed |= r.changed();
        ui.end_row();
        ui.label("Step");
        let r = ui.add_sized(
            size,
            egui::DragValue::new(&mut s.step)
                .range(0.1..=50.0)
                .suffix(" %"),
        );
        changed |= r.changed();
        ui.end_row();
        ui.label("Every");
        let r = ui.add_sized(
            size,
            egui::DragValue::new(&mut s.every)
                .range(1..=99)
                .suffix(" passes"),
        );
        changed |= r.changed();
        ui.end_row();
    });
    if changed {
        s.start = Speed::from_percent(start).value;
        s.target = Speed::from_percent(target).value;
        view.aux.pr.trainer = s;
        view.aux.dirty = true;
    }
    if running {
        ui.weak("applies at the next start");
    }
}

fn options(ui: &mut egui::Ui, view: &mut View, driver: &mut TrainerDriver) {
    let before = driver.opts;
    ui.label("At the target");
    ui.horizontal_wrapped(|ui| {
        for a in AtTarget::ALL {
            let b = button(a.label()).selected(driver.opts.at_target == a);
            if ui.add(b).clicked() {
                driver.opts.at_target = a;
            }
        }
    });
    ui.checkbox(&mut driver.opts.gate, "Manual gate")
        .on_hover_text("the speed steps only after Ctrl+Enter confirms a clean pass");
    ui.checkbox(&mut driver.opts.resume, "Resume from saved speed")
        .on_hover_text("start from the speed this loop last reached");
    ui.checkbox(&mut driver.opts.chime, "Chime at target");
    if driver.opts != before {
        driver.opts.store(&mut view.session);
        view.aux.dirty = true;
    }
}
