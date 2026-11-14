// SPDX-License-Identifier: GPL-3.0-or-later
//! Headless GUI tests. Snapshots need software Vulkan:
//! `VK_DRIVER_FILES=$LAVAPIPE_ICD cargo test -p slowdown-gui`.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use slowdown_engine::{Engine, EngineConfig};
use slowdown_gui::App;
use slowdown_gui::theme::{MIN_CONTROL, ThemeChoice};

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
fn primary_controls_are_at_least_44px() {
    let h = harness(ThemeChoice::Dark);
    let open = h.get_by_label("Open");
    let r = open.rect();
    assert!(
        r.width() >= MIN_CONTROL && r.height() >= MIN_CONTROL,
        "Open is {}x{}",
        r.width(),
        r.height()
    );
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
