// SPDX-License-Identifier: GPL-3.0-or-later
//! The speed trainer in the practice row (M3-15b; SPEC-TRAIN-001, SPEC-GUI-001 AC1).
//!
//! One toggle with a one-line summary and a thin progress bar. The settings are the
//! drawer's Trainer tab (`trainer_panel.rs`, M4-17); the toggle runs the same `TrainerDriver`.

use lento_control::train::Pr;
use lento_control::{TrainerDriver, View};
use lento_engine::Engine;

use crate::theme::{MIN_CONTROL, Tokens};
use crate::transport::send_all;

/// `60 -> 100 %, +5 every 2` (and `, pass 3` while running).
pub fn summary(pr: &Pr) -> String {
    // While running, the settings the engine runs; edits apply at the next start.
    let running = pr.progress.filter(|p| p.running);
    let t = running.as_ref().map_or(&pr.trainer, |p| &p.settings);
    let mut s = tr!(
        "trainer-summary",
        "start" => format!("{:.0}", t.start.percent()),
        "target" => format!("{:.0}", t.target.percent()),
        "step" => t.step,
        "every" => t.every
    );
    if let Some(p) = running {
        s += &tr!("trainer-summary-pass", "n" => p.passes + 1);
    }
    s
}

/// The toggle, summary, progress bar and settings popover.
pub fn show(
    ui: &mut egui::Ui,
    view: &mut View,
    engine: &Engine,
    t: &Tokens,
    driver: &mut TrainerDriver,
) {
    let running = driver.running(view);
    let mut b = egui::Button::new(
        egui::RichText::new(tr!("trainer-button")).color(if running {
            t.on_accent
        } else {
            t.text
        }),
    )
    .min_size(egui::Vec2::splat(MIN_CONTROL));
    if running {
        b = b.fill(t.accent);
    }
    let r = ui
        .add_enabled(running || view.region.is_some(), b)
        .on_disabled_hover_text(tr!("trainer-needs-loop"));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr!("trainer-button")));
    if r.clicked() {
        let c = driver.toggle(view);
        send_all(view, engine, c);
    }
    ui.weak(match driver.gate_speed() {
        Some(sp) => tr!("trainer-gate", "speed" => format!("{sp:.1}")),
        None => summary(&view.aux.pr),
    });
    if let Some(p) = view.aux.pr.progress.filter(|p| p.running) {
        ui.add(
            egui::ProgressBar::new(p.progress.clamp(0.0, 1.0))
                .desired_width(60.0)
                .desired_height(4.0)
                .fill(t.accent),
        );
    }
}
