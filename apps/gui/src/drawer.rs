// SPDX-License-Identifier: GPL-3.0-or-later
//! The tabbed drawer (SPEC-GUI-001 `[v1]`, GUI-014): a panel on the right, or a bottom sheet
//! below 900 px (`control::placement`). The tabs are empty here; each panel of M4-15..18
//! fills one `body` arm from its own file.

use lento_control::{Placement, Shell, Tab, placement};

use crate::theme::MIN_CONTROL;

/// Width of the side drawer in logical px.
pub const WIDTH: f32 = 340.0;
/// The bottom sheet's height: this share of the window, at most [`SHEET_MAX`] px.
const SHEET_SHARE: f32 = 0.45;
const SHEET_MAX: f32 = 260.0;

/// Draws the drawer when open, in its place for the window width `width`.
pub fn show(ui: &mut egui::Ui, shell: &mut Shell, width: f32, height: f32) {
    if !shell.drawer {
        return;
    }
    match placement(width) {
        Placement::Side => {
            egui::Panel::right("drawer")
                .exact_size(WIDTH)
                .show(ui, |ui| content(ui, shell, f32::INFINITY));
        }
        Placement::BottomSheet => {
            let h = (height * SHEET_SHARE).min(SHEET_MAX);
            let ctx = ui.ctx().clone();
            egui::Area::new(egui::Id::unique("drawer_sheet"))
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::LEFT_BOTTOM, [0.0, 0.0])
                .show(&ctx, |ui| {
                    egui::Frame::new()
                        .fill(ui.visuals().panel_fill)
                        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
                        .inner_margin(egui::Margin::same(6))
                        .show(ui, |ui| {
                            ui.set_width(width - 14.0);
                            content(ui, shell, h - 14.0);
                        });
                });
        }
    }
}

/// The tab strip and the open tab's body.
fn content(ui: &mut egui::Ui, shell: &mut Shell, max_height: f32) {
    ui.horizontal_wrapped(|ui| {
        for t in Tab::ALL {
            let b = egui::Button::new(t.label())
                .selected(shell.tab == t)
                .min_size(egui::Vec2::splat(MIN_CONTROL));
            if ui.add(b).clicked() {
                shell.tab = t;
            }
        }
    });
    ui.separator();
    egui::ScrollArea::vertical()
        .max_height((max_height - MIN_CONTROL - 16.0).max(0.0))
        .auto_shrink([false, false])
        .show(ui, |ui| body(ui, shell.tab));
}

/// One tab's content. Empty until its panel lands.
fn body(ui: &mut egui::Ui, tab: Tab) {
    match tab {
        Tab::Loops | Tab::Eq | Tab::Trainer | Tab::Export => {
            ui.weak("Nothing here yet.");
        }
    }
}
