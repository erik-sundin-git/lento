// SPDX-License-Identifier: GPL-3.0-or-later
//! The three-step first-run hint (M6-14, SPEC-GUI-031 `[v1]`): a small non-modal window that
//! says how to loop, set A/B and use the trainer. "Don't show again" is saved to the config;
//! closing only hides it for this run.

use crate::settings::Change;

const STEPS: usize = 3;

/// The hint's state. Hidden until `show_hint` is called by the config (not dismissed).
#[derive(Debug, Default)]
pub struct FirstRun {
    visible: bool,
    step: usize,
    /// Offered once per run: a later `apply_config` never brings it back (M6-14 review).
    offered: bool,
}

impl FirstRun {
    /// Shows the hint from step one, at most once per run.
    pub fn show_hint(&mut self) {
        if self.offered {
            return;
        }
        self.offered = true;
        self.visible = true;
        self.step = 0;
    }

    pub fn visible(&self) -> bool {
        self.visible
    }

    pub fn step(&self) -> usize {
        self.step
    }

    fn text(&self) -> String {
        match self.step {
            0 => tr!("first-run-step-1"),
            1 => tr!("first-run-step-2"),
            _ => tr!("first-run-step-3"),
        }
    }

    /// Draws the hint; returns the change to save when "Don't show again" was pressed.
    pub fn show(&mut self, ctx: &egui::Context) -> Option<Change> {
        if !self.visible {
            return None;
        }
        let mut out = None;
        let mut close = false;
        egui::Window::new(tr!("first-run-title"))
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-12.0, -90.0))
            .show(ctx, |ui| {
                ui.set_max_width(320.0);
                ui.label(tr!(
                    "first-run-progress",
                    "n" => self.step + 1,
                    "total" => STEPS
                ));
                ui.label(self.text());
                ui.horizontal(|ui| {
                    ui.add_enabled_ui(self.step > 0, |ui| {
                        if ui.button(tr!("first-run-back")).clicked() {
                            self.step -= 1;
                        }
                    });
                    ui.add_enabled_ui(self.step + 1 < STEPS, |ui| {
                        if ui.button(tr!("first-run-next")).clicked() {
                            self.step += 1;
                        }
                    });
                });
                ui.horizontal(|ui| {
                    if ui.button(tr!("first-run-dont-show")).clicked() {
                        out = Some(Change::DismissFirstRunHint);
                        close = true;
                    }
                    if ui.button(tr!("first-run-close")).clicked() {
                        close = true;
                    }
                });
            });
        if close {
            self.visible = false;
        }
        out
    }
}
