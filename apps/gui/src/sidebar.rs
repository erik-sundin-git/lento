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

/// How near the sidebar's top or bottom edge a dragged song scrolls it, and how fast (px, px/s).
const SCROLL_EDGE: f32 = 32.0;
const SCROLL_SPEED: f32 = 600.0;

/// A recent song on its way to the playlist (the drag-and-drop payload).
struct DraggedSong {
    path: PathBuf,
    /// The title the Recent list has, for the playlist row.
    title: Option<String>,
    /// What the row shows.
    name: String,
}

/// While a recent song is dragged: its name at the pointer, `target` (the playlist section)
/// outlined, and scrolling near the edges, since a long recent list pushes the playlist out
/// of view. Returns the song when it is released over `target`.
fn drag_song(ui: &mut egui::Ui, target: egui::Rect) -> Option<PlMsg> {
    let ctx = ui.ctx().clone();
    let song = egui::DragAndDrop::payload::<DraggedSong>(&ctx)?;
    let pos = ctx.pointer_latest_pos()?;
    let view = ui.clip_rect();
    let over = target.intersect(view).contains(pos);
    if ctx.input(|i| i.pointer.any_released()) {
        egui::DragAndDrop::clear_payload(&ctx);
        return over.then(|| PlMsg::AddTitled(song.path.clone(), song.title.clone()));
    }
    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    if over {
        ui.painter().rect_stroke(
            target.intersect(view).shrink(1.0),
            4.0,
            egui::Stroke::new(2.0, ui.visuals().selection.bg_fill),
            egui::StrokeKind::Inside,
        );
    }
    egui::Area::new(egui::Id::unique("dragged_song"))
        .order(egui::Order::Tooltip)
        .interactable(false)
        .fixed_pos(pos + egui::vec2(12.0, 12.0))
        .show(&ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_max_width(WIDTH);
                ui.add(egui::Label::new(&song.name).truncate());
            });
        });
    if view.x_range().contains(pos.x) {
        let step = SCROLL_SPEED * ctx.input(|i| i.stable_dt).min(0.05);
        let dy = if pos.y > view.bottom() - SCROLL_EDGE {
            -step
        } else if pos.y < view.top() + SCROLL_EDGE {
            step
        } else {
            return None;
        };
        ui.scroll_with_delta_animation(egui::vec2(0.0, dy), egui::style::ScrollAnimation::none());
        ctx.request_repaint();
    }
    None
}

/// The sidebar panel, `width` wide to start with; returns the width as drawn (it is
/// resizable). A click on a recent song opens it; a right click offers "Add to playlist",
/// and so does dragging it onto the playlist section.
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
                        let b = egui::Button::new(&name)
                            .truncate()
                            .sense(egui::Sense::click_and_drag())
                            .min_size(egui::vec2(ui.available_width(), MIN_CONTROL));
                        let resp = ui.add_enabled(!r.missing, b).on_hover_text(&r.path);
                        if resp.clicked() {
                            files.open(PathBuf::from(&r.path));
                        }
                        if resp.drag_started() {
                            resp.dnd_set_drag_payload(DraggedSong {
                                path: PathBuf::from(&r.path),
                                title: r.title.clone(),
                                name,
                            });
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
                    let top = ui.cursor().min;
                    crate::playlists::show(ui, files);
                    // The section reaches down to the sidebar's end, under the last row.
                    let bottom = ui.min_rect().bottom().max(ui.clip_rect().bottom());
                    let target =
                        egui::Rect::from_min_max(top, egui::pos2(ui.max_rect().right(), bottom));
                    if let Some(m) = drag_song(ui, target) {
                        crate::playlists::done(files, m);
                    }
                });
        })
        .response
        .rect
        .width()
}
