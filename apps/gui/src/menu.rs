// SPDX-License-Identifier: GPL-3.0-or-later
//! The menu bar (SPEC-GUI-001 `[v1]`). The entries, their keys and when they apply come from
//! `control::menu`; a click returns the `Bound` to run, as a key press would.

use lento_control::i18n::I18n;
use lento_control::menu::{Entry, enabled, menus, shortcut};
use lento_control::{Bound, UiAction};

use crate::files::Files;

/// Height of the menu bar's titles; the menus themselves are an extra, not a primary control.
const BAR_HEIGHT: f32 = 32.0;

/// Draws the bar. Returns the entry clicked this frame.
pub fn show(ui: &mut egui::Ui, files: &Files, i18n: &I18n) -> Option<Bound> {
    let view = files.view();
    let mut chosen = None;
    egui::Panel::top("menubar").show(ui, |ui| {
        ui.spacing_mut().interact_size.y = BAR_HEIGHT;
        egui::MenuBar::new().ui(ui, |ui| {
            for menu in menus() {
                ui.menu_button(i18n.tr(menu.title_id), |ui| {
                    for entry in menu.entries {
                        match entry {
                            Entry::Separator => {
                                ui.separator();
                            }
                            Entry::Item { id, to, .. } => {
                                let mut b = egui::Button::new(i18n.tr(id));
                                if let Some(keys) = shortcut(to) {
                                    b = b.shortcut_text(keys);
                                }
                                if ui.add_enabled(enabled(view, to), b).clicked() {
                                    chosen = Some(to);
                                    ui.close();
                                }
                                if to == Bound::Ui(UiAction::Open) {
                                    files.recent_menu(ui);
                                }
                            }
                        }
                    }
                });
            }
        });
    });
    chosen
}
