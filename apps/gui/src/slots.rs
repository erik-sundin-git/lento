// SPDX-License-Identifier: GPL-3.0-or-later
//! Saved-loop slots in the header (M3-15a; SPEC-GUI-001 AC1, SPEC-LOOP-020).
//!
//! Nine compact buttons: a click recalls (`Action::RecallSlot`, through `plan`), the context
//! menu renames, deletes or overwrites. A save button opens a small name prompt that starts
//! at `Loop n`. Empty slots are dim.

use lento_control::{Action, View};
use lento_engine::Engine;

use crate::transport::dispatch;

/// What the slot row is asking the user for.
#[derive(Debug, Default)]
pub struct Slots {
    /// The save prompt's text.
    saving: Option<String>,
    /// Rename prompt: the loop id and the text.
    renaming: Option<(String, String)>,
}

/// The text of a slot button: `1 Intro` or just `1` when empty.
pub fn slot_text(view: &View, slot: u8) -> String {
    match view.slot_loop(slot) {
        Some((_, name)) => format!("{slot} {name}"),
        None => slot.to_string(),
    }
}

impl Slots {
    pub fn asking(&self) -> bool {
        self.saving.is_some() || self.renaming.is_some()
    }

    /// Opens the save prompt (the `Ctrl+L` key of M3-09 calls this too).
    pub fn begin_save(&mut self, view: &View) {
        if view.region.is_some() {
            self.saving = Some(view.default_loop_name());
        }
    }

    /// The button row, for the header.
    pub fn show(&mut self, ui: &mut egui::Ui, view: &mut View, engine: &Engine) {
        let mut acts = Vec::new();
        let save = ui
            .add_enabled(
                view.region.is_some(),
                egui::Button::new(tr!("loops-save-loop")),
            )
            .on_disabled_hover_text(tr!("loops-set-loop-first"));
        if save.clicked() {
            self.begin_save(view);
        }
        for slot in 1..=9u8 {
            let full = view
                .slot_loop(slot)
                .map(|(id, name)| (id.to_owned(), name.to_owned()));
            let text = slot_text(view, slot);
            let active = full
                .as_ref()
                .is_some_and(|(id, _)| view.session.active_loop.as_deref() == Some(id));
            let rich = egui::RichText::new(text.clone());
            let rich = if full.is_none() { rich.weak() } else { rich };
            let r = ui.add(egui::Button::new(rich).selected(active));
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, text.clone()));
            if r.clicked() {
                acts.push(Action::RecallSlot(slot));
            }
            if let Some((id, name)) = full {
                r.context_menu(|ui| {
                    if ui.button(tr!("loops-rename")).clicked() {
                        self.renaming = Some((id.clone(), name.clone()));
                        ui.close();
                    }
                    if ui
                        .add_enabled(
                            view.region.is_some(),
                            egui::Button::new(tr!("loops-overwrite")),
                        )
                        .on_disabled_hover_text(tr!("loops-set-loop-first"))
                        .clicked()
                    {
                        view.overwrite_loop(&id);
                        ui.close();
                    }
                    if ui.button(tr!("loops-delete")).clicked() {
                        view.delete_loop_id(&id);
                        ui.close();
                    }
                });
            }
        }
        for a in acts {
            dispatch(view, engine, a);
        }
    }

    /// The name prompts, as small windows.
    pub fn prompts(&mut self, ctx: &egui::Context, view: &mut View) {
        if let Some(text) = &mut self.saving {
            match name_prompt(ctx, &tr!("loops-save-loop"), text) {
                Some(true) => {
                    let name = std::mem::take(text);
                    view.save_loop_named(&name);
                    self.saving = None;
                }
                Some(false) => self.saving = None,
                None => {}
            }
        }
        if let Some((id, text)) = &mut self.renaming {
            match name_prompt(ctx, &tr!("loops-rename-loop"), text) {
                Some(true) => {
                    view.rename_loop_id(id, text);
                    self.renaming = None;
                }
                Some(false) => self.renaming = None,
                None => {}
            }
        }
    }
}

/// A one-line name prompt: `Some(true)` on OK or Enter, `Some(false)` on Cancel or Esc.
pub(crate) fn name_prompt(ctx: &egui::Context, title: &str, text: &mut String) -> Option<bool> {
    let mut out = None;
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_TOP, [0.0, 80.0])
        .show(ctx, |ui| {
            let edit = ui.add(egui::TextEdit::singleline(text).desired_width(220.0));
            if !edit.has_focus() && !edit.lost_focus() {
                edit.request_focus();
            }
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            ui.horizontal(|ui| {
                if ui.button(tr!("dialog-ok")).clicked() || enter {
                    out = Some(true);
                }
                if ui.button(tr!("dialog-cancel")).clicked() {
                    out = Some(false);
                }
            });
        });
    if out.is_none() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        out = Some(false);
    }
    out
}
