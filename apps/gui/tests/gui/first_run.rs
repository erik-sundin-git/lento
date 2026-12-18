// SPDX-License-Identifier: GPL-3.0-or-later
//! The first-run hint (M6-14, SPEC-GUI-031 `[v1]`).
#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use lento_engine::{Engine, EngineConfig};
use lento_gui::App;

fn harness(name: &str, hint: Option<bool>) -> (Harness<'static, App>, PathBuf) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("first-run-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.toml");
    std::fs::write(&path, "[gui]\ntheme = \"dark\"\n").unwrap();
    let (engine, rx) = Engine::new(EngineConfig::default()).expect("null engine");
    let mut app = App::new(&egui::Context::default(), engine, rx, None, None);
    let flags = lento_config::Overrides {
        config: Some(path.clone()),
        ..Default::default()
    };
    let mut config = lento_config::load_with(&flags, None, |k| {
        (k == "LENTO_SESSION_DIR").then(|| "/tmp/s".to_owned())
    })
    .unwrap()
    .config;
    config.gui.language = Some("en".into());
    config.gui.first_run_hint = hint;
    app.apply_config(&config, Some(path.clone()));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 720.0))
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run();
    (h, path)
}

#[test]
fn hint_shows_on_a_fresh_config_and_steps_advance() {
    let (mut h, _) = harness("steps", None);
    assert_eq!(h.state().first_run_hint(), Some(0));
    assert!(h.query_by_label_contains("Drag on the waveform").is_some());
    h.get_by_label("Next").click();
    h.run();
    assert_eq!(h.state().first_run_hint(), Some(1));
    assert!(h.query_by_label_contains("press [").is_some());
    h.get_by_label("Next").click();
    h.run();
    assert!(h.query_by_label_contains("Ctrl+T").is_some());
    h.get_by_label("Back").click();
    h.run();
    assert_eq!(h.state().first_run_hint(), Some(1));
}

#[test]
fn dont_show_again_saves_the_key_and_hides_the_hint() {
    let (mut h, path) = harness("dismiss", None);
    h.get_by_label("Don't show again").click();
    let t = Instant::now();
    loop {
        h.run();
        let text = std::fs::read_to_string(&path).unwrap();
        if text.contains("first_run_hint = false") {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(5), "not saved: {text}");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(h.state().first_run_hint(), None);
}

#[test]
fn close_hides_for_this_run_only() {
    let (mut h, path) = harness("close", None);
    h.get_by_label("Close").click();
    h.run();
    assert_eq!(h.state().first_run_hint(), None);
    std::thread::sleep(Duration::from_millis(200));
    assert!(
        !std::fs::read_to_string(&path)
            .unwrap()
            .contains("first_run_hint")
    );
}

#[test]
fn a_dismissed_config_shows_no_hint() {
    let (h, _) = harness("off", Some(false));
    assert_eq!(h.state().first_run_hint(), None);
    assert!(h.query_by_label("Don't show again").is_none());
}
