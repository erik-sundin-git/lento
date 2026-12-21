// SPDX-License-Identifier: GPL-3.0-or-later
//! The tabbed drawer (SPEC-GUI-001 `[v1]`, GUI-014): a panel on the right, or a bottom sheet
//! below 900 px (`control::placement`). The tabs are empty here; each panel of M4-15..18
//! fills one `body` arm from its own file.

use lento_control::{Placement, Shell, Tab, TrainerDriver, Undo, View, placement};
use lento_engine::Engine;

use crate::loops_panel::LoopsPanel;
use crate::theme::{MIN_CONTROL, Tokens};
use crate::trainer_panel::TrainerPanel;

/// What the panels need to draw and act (each panel's state lives in its own file).
pub struct Panels<'a> {
    pub view: &'a mut View,
    pub engine: &'a Engine,
    pub tokens: &'a Tokens,
    pub loops: &'a mut LoopsPanel,
    pub undo: &'a mut Undo,
    pub trainer: &'a mut TrainerPanel,
    pub driver: &'a mut TrainerDriver,
    pub export: &'a mut crate::export_panel::ExportPanel,
    pub stems: &'a mut crate::stems_panel::StemsPanel,
    pub stems_setup: &'a crate::stems_panel::StemsSetup,
    pub song: Option<&'a std::path::Path>,
}

/// Default (and smallest) width of the side drawer in logical px.
pub const WIDTH: f32 = 340.0;
/// The widest the side drawer can be dragged.
pub const MAX_WIDTH: f32 = 600.0;

/// `w` limited to the drawer's width range.
pub fn clamp_width(w: f32) -> f32 {
    w.clamp(WIDTH, MAX_WIDTH)
}
/// The bottom sheet's height in logical px. It is a layout region below the practice controls
/// and the transport, which stay visible (SPEC-GUI-001 AC2).
pub const SHEET_HEIGHT: f32 = 116.0;

/// Whether the drawer is open as a bottom sheet in a window of `width`.
pub fn sheet_open(shell: &Shell, width: f32) -> bool {
    shell.drawer && placement(width) == Placement::BottomSheet
}

/// Draws the drawer when open, in its place for the window width `width`. Call it after the
/// bottom panels it must sit above and before the central panel.
/// The side drawer is resizable from `side_width`; returns its width as drawn (`None` when
/// closed or a bottom sheet).
pub fn show(
    ui: &mut egui::Ui,
    shell: &mut Shell,
    width: f32,
    side_width: f32,
    p: &mut Panels,
) -> Option<f32> {
    if !shell.drawer {
        return None;
    }
    match placement(width) {
        Placement::Side => Some(
            egui::Panel::right("drawer")
                .resizable(true)
                .default_size(side_width)
                .size_range(WIDTH..=MAX_WIDTH)
                .show(ui, |ui| content(ui, shell, p))
                .response
                .rect
                .width(),
        ),
        Placement::BottomSheet => {
            egui::Panel::bottom("drawer_sheet")
                .exact_size(SHEET_HEIGHT)
                .show(ui, |ui| content(ui, shell, p));
            None
        }
    }
}

/// The tab strip and the open tab's body.
fn content(ui: &mut egui::Ui, shell: &mut Shell, p: &mut Panels) {
    // One row at any width (M5-20, G10): tighter spacing, and a horizontal scroll when the
    // five tabs still do not fit.
    egui::ScrollArea::horizontal()
        .id_salt("drawer_tabs")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            let seen_id = egui::Id::NULL.with("drawer_tab_seen");
            let shown: Option<Tab> = ui.data(|d| d.get_temp(seen_id));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.spacing_mut().button_padding.x = 5.0;
                for t in Tab::ALL {
                    let b = egui::Button::new(tab_label(t))
                        .selected(shell.tab == t)
                        .min_size(egui::Vec2::splat(MIN_CONTROL));
                    let r = ui.add(b);
                    if r.clicked() {
                        shell.tab = t;
                    }
                    if shell.tab == t && shown != Some(t) {
                        r.scroll_to_me(None);
                        ui.data_mut(|d| d.insert_temp(seen_id, t));
                    }
                }
            });
        });
    ui.separator();
    egui::ScrollArea::vertical()
        .max_height(ui.available_height().max(0.0))
        .auto_shrink([false, false])
        .show(ui, |ui| body(ui, shell.tab, p));
}

fn tab_label(t: Tab) -> String {
    match t {
        Tab::Loops => tr!("drawer-tab-loops"),
        Tab::Eq => tr!("drawer-tab-eq"),
        Tab::Trainer => tr!("drawer-tab-trainer"),
        Tab::Export => tr!("drawer-tab-export"),
        Tab::Stems => tr!("drawer-tab-stems"),
    }
}

/// One tab's content. Empty until its panel lands.
fn body(ui: &mut egui::Ui, tab: Tab, p: &mut Panels) {
    match tab {
        Tab::Loops => p.loops.show(ui, p.view, p.engine, p.undo, p.tokens),
        Tab::Trainer => p.trainer.show(ui, p.view, p.engine, p.driver, p.tokens),
        Tab::Eq => crate::mix_panel::show(ui, p.view, p.engine, p.tokens),
        Tab::Export => p.export.show(ui, p.view, p.song, p.stems.pcm(), p.tokens),
        Tab::Stems => p
            .stems
            .show(ui, p.view, p.engine, p.song, p.stems_setup, p.tokens),
    }
}
