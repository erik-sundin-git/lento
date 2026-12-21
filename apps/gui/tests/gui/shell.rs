// SPDX-License-Identifier: GPL-3.0-or-later
//! Headless GUI tests. Snapshots need software Vulkan:
//! `VK_DRIVER_FILES=$LAVAPIPE_ICD cargo test -p lento-gui`.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use lento_engine::{Engine, EngineConfig};
use lento_gui::App;
use lento_gui::theme::ThemeChoice;

/// A null-audio engine in a 1280x720 window.
fn harness(choice: ThemeChoice) -> Harness<'static, App> {
    let (engine, rx) = Engine::new(EngineConfig::default()).expect("null engine");
    let ctx = egui::Context::default();
    let mut app = App::new(&ctx, engine, rx, Some("No audio device".into()), None);
    app.set_theme(choice);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 720.0))
        .wgpu()
        .build_ui_state(
            |ui, app: &mut App| {
                app.show(ui);
            },
            app,
        );
    h.run();
    h
}

#[test]
fn regions_are_present_and_status_shows() {
    let h = harness(ThemeChoice::Dark);
    let _ = h.get_by_label("No song");
    let _ = h.get_by_label("No audio device");
}

#[test]
fn the_header_has_no_open_recent_or_settings_buttons() {
    let h = harness(ThemeChoice::Dark);
    for t in ["Open", "Recent", "Settings"] {
        assert!(h.query_by_label(t).is_none(), "header still has {t}");
    }
}

#[test]
fn snapshot_dark() {
    harness(ThemeChoice::Dark).snapshot("shell_dark");
}

#[test]
fn snapshot_light() {
    harness(ThemeChoice::Light).snapshot("shell_light");
}

#[test]
fn snapshot_high_contrast() {
    harness(ThemeChoice::HighContrast).snapshot("shell_high_contrast");
}

#[test]
fn the_sidebar_has_no_folders_section() {
    let mut h = harness(ThemeChoice::Dark);
    h.state_mut().set_shell(lento_control::Shell {
        sidebar: true,
        ..Default::default()
    });
    h.run();
    assert!(h.query_by_label("Folders").is_none());
    assert!(h.query_by_label("No folders yet").is_none());
}

/// M7-13b: dragging the sidebar's right edge keeps the new width after the release.
#[test]
fn sidebar_resize_sticks_after_release() {
    use egui::{Event, PointerButton, pos2};
    let mut h = harness(ThemeChoice::Dark);
    let mut s = h.state().shell();
    s.sidebar = true;
    h.state_mut().set_shell(s);
    h.run();
    let w0 = h.state().panel_widths()[0];
    let y = 300.0;
    let from = pos2(w0, y);
    h.event(Event::PointerMoved(from));
    h.run();
    h.event(Event::PointerButton {
        pos: from,
        button: PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    h.run();
    for k in 1..=4 {
        h.event(Event::PointerMoved(from + egui::vec2(25.0 * k as f32, 0.0)));
        h.run();
    }
    let to = from + egui::vec2(100.0, 0.0);
    h.event(Event::PointerButton {
        pos: to,
        button: PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    for _ in 0..5 {
        h.run();
    }
    let w1 = h.state().panel_widths()[0];
    assert!((w1 - (w0 + 100.0)).abs() < 10.0, "width {w0} -> {w1}");
}
