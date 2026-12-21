// SPDX-License-Identifier: GPL-3.0-or-later
//! The playlist list in the sidebar (SPEC-SESS-025, SPEC-PLAY-010 AC4): add (dialog and
//! drop), remove, reorder (`Ctrl/Shift+Up/Down` on a focused row), save, import and export
//! `.m3u`/`.m3u8`, auto-advance and loop. The logic is `control::Nav`; file dialogs and
//! reads and writes run on helper threads (`Files::spawn_list`).

use std::path::{Path, PathBuf};

use lento_control::Nav;
use lento_session::Playlist;

use crate::files::Files;
use crate::theme::MIN_CONTROL;

/// What a playlist helper thread reports back.
pub enum PlMsg {
    Add(PathBuf),
    /// A recent file, with the title the Recent list shows.
    AddTitled(PathBuf, Option<String>),
    Loaded(Playlist, PathBuf),
    Saved(PathBuf),
    Status(String),
}

fn is_m3u(p: &Path) -> bool {
    p.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("m3u") || e.eq_ignore_ascii_case("m3u8"))
}

fn import(files: &Files, p: PathBuf) {
    files.spawn_list(move || {
        Some(match Playlist::load_m3u(&p) {
            Ok(l) => PlMsg::Loaded(l, p),
            Err(e) => PlMsg::Status(tr!(
                "playlist-cannot-read",
                "path" => p.display(),
                "error" => e
            )),
        })
    });
}

/// Files dropped on the window: over the sidebar they join the playlist, a playlist file
/// replaces it, anything else opens the first song.
pub fn dropped(files: &mut Files, paths: Vec<PathBuf>, over_list: bool) {
    for (i, p) in paths.into_iter().enumerate() {
        match (is_m3u(&p), over_list, i) {
            (true, _, _) => import(files, p),
            (false, true, _) => _ = files.view.aux.nav.add(&p),
            (false, false, 0) => files.open(p),
            _ => {}
        }
    }
}

/// A helper finished.
pub fn done(files: &mut Files, m: PlMsg) {
    match m {
        PlMsg::Add(p) if is_m3u(&p) => import(files, p),
        PlMsg::Add(p) => _ = files.view.aux.nav.add(&p),
        PlMsg::AddTitled(p, t) => _ = files.view.aux.nav.add_titled(&p, t),
        PlMsg::Loaded(list, file) => {
            let nav = &mut files.view.aux.nav;
            let current = nav
                .current
                .and_then(|i| nav.list.tracks.get(i))
                .map(|t| t.path.clone());
            *nav = Nav::new(list);
            nav.file = Some(file);
            if let Some(c) = current {
                nav.note_opened(Path::new(&c));
            }
        }
        PlMsg::Saved(p) => {
            files.view.aux.nav.file = Some(p);
            files.view.aux.nav.dirty = false;
            files.set_status(tr!("playlist-saved"));
        }
        PlMsg::Status(s) => files.set_status(s),
    }
}

/// Writes the list to `file` (asks where when `None`), off the UI thread.
fn save(files: &Files, file: Option<PathBuf>) {
    let list = files.view.aux.nav.list.clone();
    files.spawn_list(move || {
        let file = match file {
            Some(f) => f,
            None => match crate::dialog::pick_save() {
                Ok(Some(f)) => f,
                Ok(None) => return None,
                Err(e) => return Some(PlMsg::Status(e)),
            },
        };
        Some(match list.save_m3u(&file) {
            Ok(()) => PlMsg::Saved(file),
            Err(e) => PlMsg::Status(tr!(
                "playlist-cannot-save",
                "path" => file.display(),
                "error" => e
            )),
        })
    });
}

/// What a chosen list of files becomes: one `Add` per file, in the chosen order.
fn add_msgs(paths: Vec<PathBuf>) -> Vec<PlMsg> {
    paths.into_iter().map(PlMsg::Add).collect()
}

fn pick(files: &Files, import_it: bool) {
    if !import_it {
        files.spawn_lists(|| match crate::dialog::pick_many(&crate::dialog::AUDIO) {
            Ok(v) => add_msgs(v),
            Err(e) => vec![PlMsg::Status(e)],
        });
        return;
    }
    files.spawn_list(
        move || match crate::dialog::pick_one(&crate::dialog::PLAYLIST) {
            Ok(Some(p)) if !is_m3u(&p) => Some(PlMsg::Status(tr!("playlist-not-m3u"))),
            Ok(Some(p)) => Some(match Playlist::load_m3u(&p) {
                Ok(l) => PlMsg::Loaded(l, p),
                Err(e) => PlMsg::Status(tr!(
                    "playlist-cannot-read",
                    "path" => p.display(),
                    "error" => e
                )),
            }),
            Ok(None) => None,
            Err(e) => Some(PlMsg::Status(e)),
        },
    );
}

fn name_of(p: &str) -> String {
    Path::new(p)
        .file_name()
        .map_or_else(|| p.to_owned(), |n| n.to_string_lossy().into_owned())
}

/// The "Playlists" section of the sidebar.
pub fn show(ui: &mut egui::Ui, files: &mut Files) {
    let focus_id = egui::Id::NULL.with("playlist_row_focus");
    ui.strong(tr!("playlist-heading"));
    // Two fixed-width, truncating buttons per row. A wrapped row of buttons sized from the
    // text grew past the panel, and the panel stores its content width (the sidebar snapped
    // back to that width when a drag ended).
    let gap = ui.spacing().item_spacing.x;
    let half = ((ui.available_width() - gap) / 2.0 - 0.5).floor();
    let b = |ui: &mut egui::Ui, t: &str| {
        ui.add_sized([half, MIN_CONTROL], egui::Button::new(t).truncate())
    };
    let nav = &files.view.aux.nav;
    let (file, has) = (nav.file.clone(), nav.active());
    let (mut add, mut open, mut save_it, mut export, mut batch) =
        (false, false, false, false, false);
    ui.horizontal(|ui| {
        add = b(ui, &tr!("playlist-add-song")).clicked();
        open = b(ui, &tr!("playlist-open-playlist")).clicked();
    });
    ui.horizontal(|ui| {
        ui.add_enabled_ui(has, |ui| {
            save_it = b(ui, &tr!("playlist-save")).clicked();
            export = b(ui, &tr!("playlist-export")).clicked();
        });
    });
    ui.horizontal(|ui| {
        batch = ui
            .add_enabled_ui(has, |ui| b(ui, &tr!("playlist-batch-export")))
            .inner
            .on_hover_text(tr!("playlist-batch-export-tip"))
            .clicked();
    });
    if add {
        pick(files, false);
    }
    if open {
        pick(files, true);
    }
    if save_it {
        save(files, file);
    }
    if export {
        save(files, None);
    }
    if batch {
        files.batch_request = true;
    }
    let nav = &mut files.view.aux.nav;
    let mut changed = false;
    changed |= ui
        .checkbox(&mut nav.list.auto_advance, tr!("playlist-auto-advance"))
        .changed();
    changed |= ui
        .checkbox(&mut nav.list.loop_playlist, tr!("playlist-loop"))
        .changed();
    if !nav.active() {
        ui.weak(tr!("playlist-empty"));
    }
    let refocus: Option<usize> = ui.ctx().data_mut(|d| d.remove_temp(focus_id.with("re")));
    let row_w = ui.available_width();
    let (mut remove, mut play, mut focus_row) = (None, None, None);
    for (i, t) in nav.list.tracks.iter().enumerate() {
        ui.horizontal(|ui| {
            let now = nav.current == Some(i);
            let sel = nav.sel == Some(i);
            let name = t.title.clone().unwrap_or_else(|| name_of(&t.path));
            let label = if now { format!("> {name}") } else { name };
            let b = egui::Button::new(label)
                .selected(sel)
                .truncate()
                .min_size(egui::vec2(row_w - MIN_CONTROL - 8.0, MIN_CONTROL));
            let r = ui.add_enabled(!t.missing, b).on_hover_text(if t.missing {
                tr!("playlist-not-found", "path" => t.path)
            } else {
                t.path.clone()
            });
            if refocus == Some(i) {
                r.request_focus();
            }
            if r.has_focus() {
                focus_row = Some(i);
            }
            if r.clicked() {
                play = Some(i);
            }
            let x = egui::Button::new("x").min_size(egui::vec2(MIN_CONTROL, MIN_CONTROL));
            if ui.add(x).on_hover_text(tr!("playlist-remove")).clicked() {
                remove = Some(i);
            }
        });
    }
    // The reorder keys belong to the list while a row has the focus (`keys::take` leaves them).
    if let Some(row) = focus_row {
        let n = ui.ctx().cumulative_pass_nr();
        ui.ctx().data_mut(|d| d.insert_temp(focus_id, n));
        let (up, down) = ui.input(|i| {
            let m = i.modifiers;
            let k = (m.ctrl || m.command || m.shift) && !m.alt;
            (
                k && i.key_pressed(egui::Key::ArrowUp),
                k && i.key_pressed(egui::Key::ArrowDown),
            )
        });
        if up || down {
            nav.sel = Some(row);
            nav.move_selected(up);
            changed = true;
            ui.ctx().data_mut(|d| {
                d.insert_temp(focus_id.with("re"), nav.sel.unwrap_or_default());
            });
            ui.ctx().request_repaint();
        }
    }
    if let Some(i) = play {
        nav.sel = Some(i);
        nav.select(i);
    }
    if let Some(i) = remove {
        nav.remove(i);
        changed = true;
    }
    nav.dirty |= changed;
}

/// The sidebar's rect, for drops (`Files::handle_input`).
pub fn note_rect(files: &mut Files, rect: egui::Rect) {
    files.list_rect = Some(rect);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multi_pick_maps_to_one_add_per_file_in_order() {
        let m = add_msgs(vec!["/b.wav".into(), "/a.wav".into()]);
        assert!(matches!(&m[..], [PlMsg::Add(x), PlMsg::Add(y)]
            if x == Path::new("/b.wav") && y == Path::new("/a.wav")));
    }
}
