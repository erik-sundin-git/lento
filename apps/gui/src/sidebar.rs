// SPDX-License-Identifier: GPL-3.0-or-later
//! The collapsible library sidebar on the left (SPEC-GUI-001 `[v1]`): recent files now;
//! folders and playlists arrive with M4-20.

use std::path::{Path, PathBuf};

use crate::files::Files;
use crate::theme::MIN_CONTROL;

/// Width of the sidebar in logical px.
pub const WIDTH: f32 = 220.0;

/// The sidebar panel. A click on a recent song opens it.
pub fn show(ui: &mut egui::Ui, files: &Files) {
    egui::Panel::left("sidebar")
        .exact_size(WIDTH)
        .show(ui, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.strong("Recent files");
                if files.recent().is_empty() {
                    ui.weak("No recent songs");
                }
                for r in files.recent() {
                    let name = r.title.clone().unwrap_or_else(|| {
                        Path::new(&r.path)
                            .file_name()
                            .map_or_else(|| r.path.clone(), |n| n.to_string_lossy().into_owned())
                    });
                    let b = egui::Button::new(name)
                        .truncate()
                        .min_size(egui::vec2(ui.available_width(), MIN_CONTROL));
                    if ui
                        .add_enabled(!r.missing, b)
                        .on_hover_text(&r.path)
                        .clicked()
                    {
                        files.open(PathBuf::from(&r.path));
                    }
                }
                ui.add_space(8.0);
                ui.strong("Folders");
                ui.weak("No folders yet");
                ui.add_space(8.0);
                ui.strong("Playlists");
                ui.weak("No playlists yet");
            });
        });
}
