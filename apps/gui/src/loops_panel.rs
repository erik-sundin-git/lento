// SPDX-License-Identifier: GPL-3.0-or-later
//! The Loops & Markers tab of the drawer (M4-16a; SPEC-GUI-013 AC4, SPEC-MARK-002 AC3,
//! SPEC-GUI-010 AC6, SPEC-LOOP-020 AC7).
//!
//! Lists saved loops and markers with editable name and times, the trainer's progress and
//! personal best, a loop from a marker to the next, Shift-click on two markers, and loop-pack
//! export and import by path. Every edit is a `View` method over `session` ops, so the
//! autosave sees it (`aux.dirty`).

use lento_control::drawer::percent_text;
use lento_control::{Undo, View, fmt_time};
use lento_engine::Engine;

use crate::theme::{MIN_CONTROL, Tokens};
use crate::transport::send_all;

/// What the tab remembers between frames.
#[derive(Debug, Default)]
pub struct LoopsPanel {
    /// The marker a Shift-click picked first (id).
    pub picked: Option<String>,
    /// The loop-pack path field; empty = next to the song.
    pub path: String,
    /// The result of the last export or import.
    pub note: String,
}

/// A text field that keeps its own buffer while focused and returns the text when the user
/// leaves it (Enter or click away) with a change; Escape drops the edit.
pub fn commit_field(
    ui: &mut egui::Ui,
    id: egui::Id,
    cur: &str,
    width: f32,
    name: &str,
) -> Option<String> {
    let focused = ui.memory(|m| m.has_focus(id));
    let mut buf = if focused {
        ui.data(|d| d.get_temp::<String>(id))
            .unwrap_or_else(|| cur.to_owned())
    } else {
        cur.to_owned()
    };
    let r = ui.add_sized(
        [width, MIN_CONTROL],
        egui::TextEdit::singleline(&mut buf).id(id).hint_text(name),
    );
    if r.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, buf.clone()));
    }
    if r.lost_focus() {
        ui.data_mut(|d| d.remove_temp::<String>(id));
        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        return (!esc && buf.trim() != cur).then_some(buf);
    }
    None
}

impl LoopsPanel {
    /// The whole tab.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        view: &mut View,
        engine: &Engine,
        undo: &mut Undo,
        t: &Tokens,
    ) {
        tools(ui, view, engine, undo);
        crate::extras::row(ui, view, engine);
        ui.separator();
        self.pack_row(ui, view);
        ui.separator();
        ui.strong("Loops");
        let rows = view.loop_rows();
        if rows.is_empty() {
            ui.weak("No saved loops: set A and B, then Save loop.");
        }
        for r in rows {
            ui.push_id(&r.id, |ui| {
                ui.horizontal(|ui| {
                    if let Some(n) = commit_field(
                        ui,
                        ui.make_persistent_id("name"),
                        &r.name,
                        130.0,
                        "Loop name",
                    ) {
                        view.rename_loop_id(&r.id, &n);
                    }
                    let recall = egui::Button::new("Recall")
                        .selected(r.active)
                        .min_size(egui::Vec2::splat(MIN_CONTROL));
                    if ui.add(recall).clicked() {
                        let c = view.recall_loop_id(&r.id);
                        send_all(view, engine, c);
                    }
                    let del = egui::Button::new("Delete").min_size(egui::Vec2::splat(MIN_CONTROL));
                    if ui.add(del).clicked() {
                        view.delete_loop_id(&r.id);
                    }
                });
                ui.horizontal(|ui| {
                    let (a, b) = (fmt_time(r.a), fmt_time(r.b));
                    let na = commit_field(ui, ui.make_persistent_id("a"), &a, 80.0, "Loop A");
                    let nb = commit_field(ui, ui.make_persistent_id("b"), &b, 80.0, "Loop B");
                    if na.is_some() || nb.is_some() {
                        let c = view.set_loop_text(&r.id, &na.unwrap_or(a), &nb.unwrap_or(b));
                        send_all(view, engine, c);
                    }
                    ui.weak(progress_text(r.reached, r.best));
                });
            });
            ui.separator();
        }
        ui.strong("Markers");
        let rows = view.marker_rows();
        if rows.is_empty() {
            ui.weak("No markers: press M to add one at the playhead.");
        }
        if self.picked.is_some() {
            ui.colored_label(t.accent, "Shift-click a second marker to loop between them");
        }
        for m in rows {
            ui.push_id(&m.id, |ui| {
                ui.horizontal(|ui| {
                    let picked = self.picked.as_deref() == Some(m.id.as_str());
                    let num = egui::Button::new(format!("#{}", m.number))
                        .selected(picked)
                        .min_size(egui::Vec2::splat(MIN_CONTROL));
                    let r = ui
                        .add(num)
                        .on_hover_text("click seeks; Shift-click picks two markers for a loop");
                    if r.clicked() {
                        if ui.input(|i| i.modifiers.shift) {
                            self.pick(view, engine, &m.id);
                        } else {
                            let c = view.click_seek(m.t);
                            send_all(view, engine, c);
                        }
                    }
                    if let Some(n) = commit_field(
                        ui,
                        ui.make_persistent_id("label"),
                        &m.label,
                        110.0,
                        "Marker name",
                    ) {
                        view.rename_marker_id(&m.id, &n);
                    }
                    let text = fmt_time(m.t);
                    if let Some(n) =
                        commit_field(ui, ui.make_persistent_id("t"), &text, 80.0, "Marker time")
                    {
                        match view.parse_time(&n) {
                            Ok(t) => view.move_marker_id(&m.id, t),
                            Err(e) => view.msg = e,
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new("Loop to next")
                                .min_size(egui::vec2(0.0, MIN_CONTROL)),
                        )
                        .clicked()
                    {
                        let c = view.loop_from_marker(&m.id);
                        send_all(view, engine, c);
                    }
                    if ui
                        .add(egui::Button::new("Delete").min_size(egui::vec2(0.0, MIN_CONTROL)))
                        .clicked()
                    {
                        view.delete_marker_id(&m.id);
                    }
                });
            });
        }
    }

    /// The first Shift-click remembers a marker, the second makes the loop.
    fn pick(&mut self, view: &mut View, engine: &Engine, id: &str) {
        match self.picked.take() {
            Some(first) if first != id => {
                let c = view.loop_between_markers(&first, id);
                send_all(view, engine, c);
            }
            Some(_) => {}
            None => self.picked = Some(id.to_owned()),
        }
    }

    /// Export and import of the loop pack, by path.
    fn pack_row(&mut self, ui: &mut egui::Ui, view: &mut View) {
        ui.horizontal(|ui| {
            ui.label("Pack file");
            ui.add(
                egui::TextEdit::singleline(&mut self.path)
                    .hint_text(default_pack(view).display().to_string())
                    .desired_width(140.0),
            );
        });
        ui.horizontal(|ui| {
            let b = |t| egui::Button::new(t).min_size(egui::Vec2::splat(MIN_CONTROL));
            let path = if self.path.trim().is_empty() {
                default_pack(view)
            } else {
                self.path.trim().into()
            };
            if ui.add(b("Export pack")).clicked() {
                self.note = view
                    .export_loops_file(&path)
                    .err()
                    .unwrap_or_else(|| view.msg.clone());
            }
            if ui.add(b("Import pack")).clicked() {
                self.note = match view.import_loops_file(&path) {
                    Ok(_) => view.msg.clone(),
                    Err(e) => e,
                };
            }
        });
        if !self.note.is_empty() {
            ui.weak(&self.note);
        }
    }
}

/// The loop helpers (SPEC-LOOP-004): halve, double, shift by the length, reset to the song's
/// start or end, undo and redo.
fn tools(ui: &mut egui::Ui, view: &mut View, engine: &Engine, undo: &mut Undo) {
    let looped = view.region.is_some();
    ui.horizontal_wrapped(|ui| {
        let b = |ui: &mut egui::Ui, text: &str, on: bool| {
            ui.add_enabled(
                on,
                egui::Button::new(text).min_size(egui::Vec2::splat(MIN_CONTROL)),
            )
            .clicked()
        };
        let cmds = if b(ui, "Halve", looped) {
            view.scale_loop(0.5)
        } else if b(ui, "Double", looped) {
            view.scale_loop(2.0)
        } else if b(ui, "Shift <", looped) {
            view.shift_loop(false)
        } else if b(ui, "Shift >", looped) {
            view.shift_loop(true)
        } else if b(ui, "A to start", looped) {
            view.reset_loop_start()
        } else if b(ui, "B to end", looped) {
            view.reset_loop_end()
        } else if b(ui, "Undo", undo.can_undo()) {
            undo.undo(view)
        } else if b(ui, "Redo", undo.can_redo()) {
            undo.redo(view)
        } else {
            vec![]
        };
        send_all(view, engine, cmds);
    });
}

/// `loops.json` next to the song (the working directory when the song is unknown).
fn default_pack(view: &View) -> std::path::PathBuf {
    let song = (view.session.media.last_path.as_deref()).map(std::path::Path::new);
    match song {
        Some(p) => p.with_extension("loops.json"),
        None => "lento-loops.json".into(),
    }
}

/// `reached 85 %, best 90 %`, or empty.
pub fn progress_text(reached: Option<f64>, best: Option<f64>) -> String {
    let mut v = Vec::new();
    if let Some(r) = reached {
        v.push(format!("reached {}", percent_text(r)));
    }
    if let Some(b) = best {
        v.push(format!("best {}", percent_text(b)));
    }
    v.join(", ")
}
