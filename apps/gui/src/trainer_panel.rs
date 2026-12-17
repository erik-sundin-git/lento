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

fn button<'a>(text: impl Into<egui::WidgetText>) -> egui::Button<'a> {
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
                tr!("trainer-stop-trainer")
            } else {
                tr!("trainer-start-trainer")
            };
            let b = ui
                .add_enabled(running || view.region.is_some(), button(&label))
                .on_disabled_hover_text(tr!("trainer-needs-loop"));
            if b.clicked() {
                let c = driver.toggle(view);
                send_all(view, engine, c);
            }
            if ui.add(button(&tr!("trainer-reset-trainer"))).clicked() {
                let c = driver.reset(view);
                send_all(view, engine, c);
            }
            if driver.gate_speed().is_some()
                && ui
                    .add(button(&tr!("trainer-clean-pass")).selected(driver.confirmed()))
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
            tr!("trainer-gate-at", "speed" => format!("{sp:.1}")),
        );
    } else if let Some(p) = view.aux.pr.progress.filter(|p| p.running) {
        ui.colored_label(
            t.accent,
            tr!(
                "trainer-running-pass",
                "speed" => format!("{:.1}", p.speed.percent()),
                "pass" => p.pass_in_step,
                "every" => p.settings.every
            ),
        );
        ui.add(
            egui::ProgressBar::new(p.progress.clamp(0.0, 1.0))
                .desired_height(6.0)
                .fill(t.accent),
        );
    } else {
        ui.weak(tr!("trainer-not-running"));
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
        ui.label(tr!("trainer-start"));
        let r = ui.add_sized(
            size,
            egui::DragValue::new(&mut start)
                .range(20.0..=200.0)
                .suffix(" %"),
        );
        changed |= r.changed();
        ui.end_row();
        ui.label(tr!("trainer-target"));
        let r = ui.add_sized(
            size,
            egui::DragValue::new(&mut target)
                .range(20.0..=200.0)
                .suffix(" %"),
        );
        changed |= r.changed();
        ui.end_row();
        ui.label(tr!("trainer-step"));
        let r = ui.add_sized(
            size,
            egui::DragValue::new(&mut s.step)
                .range(0.1..=50.0)
                .suffix(" %"),
        );
        changed |= r.changed();
        ui.end_row();
        ui.label(tr!("trainer-every"));
        let r = ui.add_sized(
            size,
            egui::DragValue::new(&mut s.every)
                .range(1..=99)
                .suffix(format!(" {}", tr!("trainer-passes-suffix"))),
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
        ui.weak(tr!("trainer-applies-next-start"));
    }
}

fn at_target_label(a: AtTarget) -> String {
    match a {
        AtTarget::Keep => tr!("trainer-at-keep"),
        AtTarget::Stop => tr!("trainer-at-stop"),
        AtTarget::Again => tr!("trainer-at-again"),
    }
}

fn options(ui: &mut egui::Ui, view: &mut View, driver: &mut TrainerDriver) {
    let before = driver.opts;
    ui.label(tr!("trainer-at-target"));
    ui.horizontal_wrapped(|ui| {
        for a in AtTarget::ALL {
            let b = button(at_target_label(a)).selected(driver.opts.at_target == a);
            if ui.add(b).clicked() {
                driver.opts.at_target = a;
            }
        }
    });
    ui.checkbox(&mut driver.opts.gate, tr!("trainer-manual-gate"))
        .on_hover_text(tr!("trainer-manual-gate-tip"));
    ui.checkbox(&mut driver.opts.resume, tr!("trainer-resume"))
        .on_hover_text(tr!("trainer-resume-tip"));
    ui.checkbox(&mut driver.opts.chime, tr!("trainer-chime"));
    if driver.opts != before {
        driver.opts.store(&mut view.session);
        view.aux.dirty = true;
    }
}
