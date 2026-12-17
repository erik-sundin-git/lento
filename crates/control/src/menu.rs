// SPDX-License-Identifier: GPL-3.0-or-later
//! The menu bar's content (M4-14b, SPEC-GUI-001 `[v1]`): menus of entries that are `Bound`s
//! of the key table, so a menu item runs the same action as its key. Toolkit-free.

use crate::actions::{Action, View};
use crate::gui_keys::{Bound, UiAction, gui_bindings, key_text};

/// One row of a menu.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Entry {
    Item { label: &'static str, to: Bound },
    Separator,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Menu {
    /// English title (tests); the GUI translates `title_id`.
    pub title: &'static str,
    /// Fluent id of the title (`menu-file`, ...).
    pub title_id: &'static str,
    pub entries: Vec<Entry>,
}

/// The menus, left to right.
pub fn menus() -> Vec<Menu> {
    use Action as A;
    use Bound::{Act, Ui};
    use Entry::{Item, Separator as Sep};
    let i = |label, to| Item { label, to };
    vec![
        Menu {
            title: "File",
            title_id: "menu-file",
            entries: vec![
                i("Open...", Ui(UiAction::Open)),
                i("Save session", Ui(UiAction::Save)),
                i("Export...", Ui(UiAction::Export)),
                Sep,
                i("Settings...", Ui(UiAction::Settings)),
            ],
        },
        Menu {
            title: "Edit",
            title_id: "menu-edit",
            entries: vec![
                i("Set A", Act(A::SetA)),
                i("Set B", Act(A::SetB)),
                i("Clear loop", Act(A::ClearLoop)),
                i("Save loop", Act(A::SaveLoop)),
                Sep,
                i("Add marker", Act(A::AddMarker)),
                i("Previous marker", Act(A::PrevMarker)),
                i("Next marker", Act(A::NextMarker)),
                Sep,
                i("Undo loop edit", Ui(UiAction::Undo)),
                i("Redo loop edit", Ui(UiAction::Redo)),
            ],
        },
        Menu {
            title: "View",
            title_id: "menu-view",
            entries: vec![
                i("Library sidebar", Ui(UiAction::ToggleSidebar)),
                i("Drawer", Ui(UiAction::ToggleDrawer)),
                i("Trainer strip", Ui(UiAction::ToggleTrainerStrip)),
                Sep,
                i("Zoom in", Ui(UiAction::ZoomIn)),
                i("Zoom out", Ui(UiAction::ZoomOut)),
                i("Zoom to song", Ui(UiAction::ZoomSong)),
                i("Zoom to loop", Ui(UiAction::ZoomLoop)),
                i("Follow playhead", Ui(UiAction::ToggleFollow)),
            ],
        },
        Menu {
            title: "Playback",
            title_id: "menu-playback",
            entries: vec![
                i("Play / pause", Act(A::TogglePlay)),
                i("Play from last start", Act(A::PlayFromLastStart)),
                i("Play from loop A", Act(A::PlayFromLoopStart)),
                Sep,
                i("Go to start", Act(A::GoStart)),
                i("Go to end", Act(A::GoEnd)),
                i("Back 2 s", Act(A::Seek(-2.0))),
                i("Forward 2 s", Act(A::Seek(2.0))),
                Sep,
                i("Loop on / off", Act(A::ToggleLoop)),
                i("Count-in on / off", Act(A::ToggleCount)),
                i("Trainer start / stop", Act(A::ToggleTrainer)),
                Sep,
                i("Speed 100%", Act(A::SpeedReset)),
                i("Reset pitch", Act(A::PitchReset)),
            ],
        },
        Menu {
            title: "Help",
            title_id: "menu-help",
            entries: vec![i("Keyboard shortcuts", Ui(UiAction::Help))],
        },
    ]
}

/// The key text of the first binding of `to` (`Ctrl+O`), if it has a key.
pub fn shortcut(to: Bound) -> Option<String> {
    gui_bindings()
        .into_iter()
        .find(|b| b.to == to)
        .map(|b| key_text(b.key))
}

/// Whether the entry applies now, as the keys do: song actions need a song, clearing or saving
/// a loop needs a loop. The loop toggle, play from A and the speed and pitch resets work
/// without either (the keys do), so they are never grey.
pub fn enabled(view: &View, to: Bound) -> bool {
    use Action as A;
    use UiAction as U;
    let song = view.duration > 0.0;
    match to {
        Bound::Ui(U::Save | U::ZoomSong | U::ZoomLoop | U::ZoomIn | U::ZoomOut) => song,
        Bound::Ui(_) => true,
        Bound::Act(A::ClearLoop | A::SaveLoop) => view.region.is_some(),
        Bound::Act(A::PlayFromLoopStart | A::ToggleLoop | A::PitchReset | A::SpeedReset) => true,
        Bound::Act(_) => song,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items() -> Vec<(&'static str, Bound)> {
        menus()
            .into_iter()
            .flat_map(|m| m.entries)
            .filter_map(|e| match e {
                Entry::Item { label, to } => Some((label, to)),
                Entry::Separator => None,
            })
            .collect()
    }

    #[test]
    fn every_entry_is_bound_to_a_key() {
        for (label, to) in items() {
            assert!(shortcut(to).is_some(), "{label} has no key");
        }
    }

    #[test]
    fn shortcuts_read_from_the_table() {
        assert_eq!(
            shortcut(Bound::Ui(UiAction::Open)).as_deref(),
            Some("Ctrl+O")
        );
        assert_eq!(
            shortcut(Bound::Ui(UiAction::ToggleDrawer)).as_deref(),
            Some("Ctrl+D")
        );
        assert_eq!(
            shortcut(Bound::Ui(UiAction::ToggleTrainerStrip)).as_deref(),
            Some("Ctrl+T")
        );
        assert_eq!(
            shortcut(Bound::Act(Action::TogglePlay)).as_deref(),
            Some("Space")
        );
    }

    #[test]
    fn song_and_loop_entries_grey_out() {
        let mut v = crate::session::new_view(
            lento_session::Session::default(),
            lento_types::Speed::NORMAL,
            lento_types::Pitch::default(),
        );
        assert!(enabled(&v, Bound::Ui(UiAction::Open)));
        assert!(!enabled(&v, Bound::Act(Action::TogglePlay)));
        for u in [UiAction::Save, UiAction::ZoomSong, UiAction::ZoomIn] {
            assert!(!enabled(&v, Bound::Ui(u)), "{u:?}");
        }
        // The keys work without a loop or a song, so these stay live.
        for a in [
            Action::ToggleLoop,
            Action::PlayFromLoopStart,
            Action::PitchReset,
            Action::SpeedReset,
        ] {
            assert!(enabled(&v, Bound::Act(a)), "{a:?}");
        }
        v.duration = 30.0;
        assert!(enabled(&v, Bound::Act(Action::TogglePlay)));
        assert!(enabled(&v, Bound::Ui(UiAction::Save)));
        assert!(!enabled(&v, Bound::Act(Action::ClearLoop)));
    }

    #[test]
    fn titles_have_english_strings() {
        let en = crate::i18n::I18n::new("en");
        for m in menus() {
            assert_eq!(en.tr(m.title_id), m.title);
        }
    }

    #[test]
    fn menu_order_is_file_edit_view_playback_help() {
        let titles: Vec<_> = menus().iter().map(|m| m.title).collect();
        assert_eq!(titles, ["File", "Edit", "View", "Playback", "Help"]);
    }
}
