// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)]
//! The menu bar (M4-14b, SPEC-GUI-001 `[v1]` AC3): entries come from the key table, run the
//! same actions as keys and grey out when they do not apply.

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use lento_engine::{Engine, EngineConfig};
use lento_gui::App;

fn harness(w: f32, h: f32, with_song: bool) -> Harness<'static, App> {
    let (engine, rx) = Engine::new(EngineConfig::default()).expect("null engine");
    let mut app = App::new(&egui::Context::default(), engine, rx, None, None);
    if with_song {
        app.view_mut().duration = 30.0;
    }
    let mut h = Harness::builder()
        .with_size(egui::vec2(w, h))
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run();
    h
}

fn open_menu(h: &mut Harness<'static, App>, title: &str) {
    h.get_by_label(title).click();
    h.run();
}

#[test]
fn menu_titles_are_present_at_both_sizes() {
    for (w, hgt) in [(1280.0, 720.0), (800.0, 480.0)] {
        let h = harness(w, hgt, false);
        for t in ["File", "Edit", "View", "Playback", "Help"] {
            let r = h.get_by_label(t).rect();
            assert!(r.right() <= w, "{t} at {w}: {r:?}");
        }
    }
}

#[test]
fn view_menu_toggles_the_panels() {
    let mut h = harness(1280.0, 720.0, false);
    open_menu(&mut h, "View");
    h.get_by_label_contains("Library sidebar").click();
    h.run();
    assert!(h.state().shell().sidebar);
    open_menu(&mut h, "View");
    h.get_by_label_contains("Drawer").click();
    h.run();
    assert!(h.state().shell().drawer);
}

#[test]
fn song_entries_are_greyed_without_a_song() {
    let mut h = harness(1280.0, 720.0, false);
    open_menu(&mut h, "Playback");
    assert!(
        h.get_by_label_contains("Play / pause")
            .accesskit_node()
            .is_disabled()
    );
    let mut h = harness(1280.0, 720.0, true);
    open_menu(&mut h, "Playback");
    assert!(
        !h.get_by_label_contains("Play / pause")
            .accesskit_node()
            .is_disabled()
    );
    // No loop yet: the loop entries stay grey, the others do not.
    let mut h = harness(1280.0, 720.0, true);
    open_menu(&mut h, "Edit");
    assert!(
        h.get_by_label_contains("Clear loop")
            .accesskit_node()
            .is_disabled()
    );
    assert!(
        !h.get_by_label_contains("Add marker")
            .accesskit_node()
            .is_disabled()
    );
}

#[test]
fn menu_entry_runs_the_key_action() {
    let mut h = harness(1280.0, 720.0, true);
    let before = h.state().view().speed.percent();
    // 100% is the default, so reset a changed speed.
    h.key_press(egui::Key::Equals);
    h.run();
    assert_eq!(h.state().view().speed.percent(), before + 5.0);
    open_menu(&mut h, "Playback");
    h.get_by_label_contains("Speed 100%").click();
    h.run();
    assert_eq!(h.state().view().speed.percent(), before);
    // A window-level (`Ui`) entry runs through the same path.
    assert!(!h.state().help_open());
    open_menu(&mut h, "Help");
    h.get_by_label_contains("Keyboard shortcuts").click();
    h.run();
    assert!(h.state().help_open());
}

#[test]
fn snapshot_menu_open() {
    let mut h = harness(1280.0, 720.0, true);
    open_menu(&mut h, "Playback");
    h.snapshot("menu_playback");
}
