// SPDX-License-Identifier: GPL-3.0-or-later
//! The settings window (M3-11, SPEC-GUI-015, SPEC-PLAY-012 AC2). Snapshots need software
//! Vulkan: `VK_DRIVER_FILES=$LAVAPIPE_ICD cargo test -p slowdown-gui`.
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use slowdown_config::{Overrides, load_with};
use slowdown_engine::{Engine, EngineConfig};
use slowdown_gui::App;
use slowdown_gui::theme::ThemeChoice;

const START: &str = "# my settings\n[gui]\nplayhead_offset_ms = 0 # tuned\nfuture_key = \"x\"\n";

/// An app with the config file `START` in a fresh directory; the dialog is open.
fn harness(name: &str, theme: ThemeChoice) -> (Harness<'static, App>, PathBuf) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("settings-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.toml");
    std::fs::write(&path, START).unwrap();
    let flags = Overrides {
        config: Some(path.clone()),
        ..Overrides::default()
    };
    let config = load_with(&flags, None, |k| {
        (k == "SLOWDOWN_SESSION_DIR").then(|| "/tmp/s".to_owned())
    })
    .unwrap()
    .config;
    let (engine, rx) = Engine::new(EngineConfig::default()).expect("null engine");
    let ctx = egui::Context::default();
    let mut app = App::new(&ctx, engine, rx, Some("No audio device".into()), None);
    app.apply_config(&config, Some(path.clone()));
    app.set_theme(theme);
    app.open_settings();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 720.0))
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run();
    (h, path)
}

/// Waits (the writer thread is asynchronous) until the file satisfies `ok`.
fn file_has(path: &Path, ok: impl Fn(&str) -> bool) -> String {
    let t0 = Instant::now();
    loop {
        let text = std::fs::read_to_string(path).unwrap();
        if ok(&text) {
            return text;
        }
        assert!(t0.elapsed() < Duration::from_secs(20), "timed out: {text}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn the_header_button_opens_the_window() {
    let (mut h, _) = harness("open", ThemeChoice::Dark);
    assert!(h.state().settings_open());
    h.get_by_label("Close window").click();
    h.run();
    assert!(!h.state().settings_open());
    h.get_by_label("Settings").click();
    h.run();
    assert!(h.state().settings_open());
}

#[test]
fn the_offset_reaches_the_estimator_and_the_file_keeps_its_other_content() {
    let (mut h, path) = harness("offset", ThemeChoice::Dark);
    assert_eq!(h.state().offset_ms(), 0);
    h.get_by_label("Offset +5 ms").click();
    h.run();
    h.get_by_label("Offset +5 ms").click();
    h.run();
    assert_eq!(h.state().offset_ms(), 10);
    let text = file_has(&path, |t| t.contains("playhead_offset_ms = 10"));
    assert!(text.contains("# my settings"), "{text}");
    assert!(text.contains("# tuned"), "{text}");
    assert!(text.contains("future_key = \"x\""), "{text}");
}

#[test]
fn a_theme_change_is_saved_and_snapshotted() {
    let (mut h, path) = harness("theme", ThemeChoice::Dark);
    h.get_by_label("Light").click();
    h.run();
    h.run();
    file_has(&path, |t| t.contains("theme = \"light\""));
    h.snapshot("settings_light");
}
