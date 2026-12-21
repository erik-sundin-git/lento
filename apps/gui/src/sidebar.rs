// SPDX-License-Identifier: GPL-3.0-or-later
//! The collapsible library sidebar on the left (SPEC-GUI-001 `[v1]`): recent files now;
//! the playlist list is `playlists.rs` (M4-20); folders are not built yet.

use std::path::{Path, PathBuf};

use crate::files::Files;
use crate::playlists::PlMsg;
use crate::theme::MIN_CONTROL;

/// Width of the sidebar in logical px.
pub const WIDTH: f32 = 220.0;

/// The width range the inner edge can be dragged within.
pub const WIDTH_RANGE: std::ops::RangeInclusive<f32> = 160.0..=480.0;

/// `w` limited to [`WIDTH_RANGE`].
pub fn clamp_width(w: f32) -> f32 {
    w.clamp(*WIDTH_RANGE.start(), *WIDTH_RANGE.end())
}

/// The sidebar panel, `width` wide to start with; returns the width as drawn (it is
/// resizable). A click on a recent song opens it; a right click offers "Add to playlist".
pub fn show(ui: &mut egui::Ui, files: &mut Files, width: f32) -> f32 {
    egui::Panel::left("sidebar")
        .resizable(true)
        .default_size(width)
        .size_range(WIDTH_RANGE)
        .show(ui, |ui| {
            crate::playlists::note_rect(files, ui.max_rect());
            // Fill the panel: a shrunk scroll area would store its content width as the panel width.
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.strong(tr!("playlist-recent-files"));
                    if files.recent().is_empty() {
                        ui.weak(tr!("playlist-no-recent"));
                    }
                    let mut add = None;
                    for r in files.recent() {
                        let name = r.title.clone().unwrap_or_else(|| {
                            Path::new(&r.path).file_name().map_or_else(
                                || r.path.clone(),
                                |n| n.to_string_lossy().into_owned(),
                            )
                        });
                        let b = egui::Button::new(name)
                            .truncate()
                            .min_size(egui::vec2(ui.available_width(), MIN_CONTROL));
                        let resp = ui.add_enabled(!r.missing, b).on_hover_text(&r.path);
                        if resp.clicked() {
                            files.open(PathBuf::from(&r.path));
                        }
                        // A disabled button senses no clicks, so its menu hangs off the row.
                        let row = if r.missing {
                            ui.interact(resp.rect, resp.id.with("menu"), egui::Sense::click())
                        } else {
                            resp
                        };
                        row.context_menu(|ui| {
                            if ui
                                .add_enabled(
                                    !r.missing,
                                    egui::Button::new(tr!("playlist-add-recent")),
                                )
                                .clicked()
                            {
                                add = Some((PathBuf::from(&r.path), r.title.clone()));
                                ui.close();
                            }
                        });
                    }
                    if let Some((p, t)) = add {
                        crate::playlists::done(files, PlMsg::AddTitled(p, t));
                    }
                    ui.add_space(8.0);
                    crate::playlists::show(ui, files);
                });
        })
        .response
        .rect
        .width()
}
