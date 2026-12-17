// SPDX-License-Identifier: GPL-3.0-or-later
//! The collapsible library sidebar on the left (SPEC-GUI-001 `[v1]`): recent files now;
//! the playlist list is `playlists.rs` (M4-20); folders are not built yet.

use std::path::{Path, PathBuf};

use crate::files::Files;
use crate::theme::MIN_CONTROL;

/// Width of the sidebar in logical px.
pub const WIDTH: f32 = 220.0;

/// The sidebar panel. A click on a recent song opens it.
pub fn show(ui: &mut egui::Ui, files: &mut Files) {
    egui::Panel::left("sidebar")
        .exact_size(WIDTH)
        .show(ui, |ui| {
            crate::playlists::note_rect(files, ui.max_rect());
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.strong(tr!("playlist-recent-files"));
                if files.recent().is_empty() {
                    ui.weak(tr!("playlist-no-recent"));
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
                ui.strong(tr!("playlist-folders"));
                ui.weak(tr!("playlist-no-folders"));
                ui.add_space(8.0);
                crate::playlists::show(ui, files);
            });
        });
}
