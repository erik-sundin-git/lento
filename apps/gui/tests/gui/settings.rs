// SPDX-License-Identifier: GPL-3.0-or-later
//! The settings window (M3-11, SPEC-GUI-015, SPEC-PLAY-012 AC2). Snapshots need software
//! Vulkan: `VK_DRIVER_FILES=$LAVAPIPE_ICD cargo test -p lento-gui`.
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use lento_config::{Overrides, load_with};
use lento_engine::{Engine, EngineConfig};
use lento_gui::App;
use lento_gui::theme::ThemeChoice;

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
    let mut config = load_with(&flags, None, |k| {
        (k == "LENTO_SESSION_DIR").then(|| "/tmp/s".to_owned())
    })
    .unwrap()
    .config;
    let (engine, rx) = Engine::new(EngineConfig::default()).expect("null engine");
    let ctx = egui::Context::default();
    let mut app = App::new(&ctx, engine, rx, Some("No audio device".into()), None);
    config.gui.language = Some("en".into());
    config.gui.first_run_hint = Some(false);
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
fn the_file_menu_opens_the_window() {
    let (mut h, _) = harness("open", ThemeChoice::Dark);
    assert!(h.state().settings_open());
    h.get_by_label("Close window").click();
    h.run();
    assert!(!h.state().settings_open());
    h.get_by_label("File").click();
    h.run();
    h.get_by_label_contains("Settings...").click();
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

/// Steps until the engine's loop echo satisfies `ok` (the engine thread is asynchronous).
fn echo_has(h: &mut Harness<'static, App>, ok: impl Fn(&lento_engine::LoopSettings) -> bool) {
    let t0 = Instant::now();
    while !h.state().loop_echo().is_some_and(|l| ok(&l)) {
        assert!(t0.elapsed() < Duration::from_secs(20), "no echo");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Focuses the slider with this label and presses `key` (a keyboard commit).
fn slider_key(h: &mut Harness<'static, App>, label: &str, key: egui::Key, times: usize) {
    h.get_by_role_and_label(egui::accesskit::Role::Slider, label)
        .focus();
    h.step();
    for _ in 0..times {
        h.key_press(key);
        h.step();
    }
}

#[test]
fn quality_reaches_the_engine() {
    let (mut h, path) = harness("quality", ThemeChoice::Dark);
    h.get_by_label("Fast").click();
    let t0 = Instant::now();
    while h.state().engine_quality() != lento_control::Quality::Fast {
        assert!(
            t0.elapsed() < Duration::from_secs(20),
            "quality not applied"
        );
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    file_has(&path, |t| t.contains("quality = \"fast\""));
}

#[test]
fn crossfade_reaches_the_engine() {
    let (mut h, _) = harness("xfade", ThemeChoice::Dark);
    let before = h.state().loop_echo().map_or(10.0, |l| l.crossfade_ms);
    slider_key(&mut h, "Loop crossfade (ms)", egui::Key::ArrowRight, 3);
    echo_has(&mut h, |l| l.crossfade_ms > before);
}

#[test]
fn pre_roll_and_count_in_reach_the_engine() {
    let (mut h, _) = harness("preroll", ThemeChoice::Dark);
    slider_key(&mut h, "Pre-roll (s)", egui::Key::ArrowRight, 2);
    slider_key(&mut h, "Count-in (beats)", egui::Key::ArrowRight, 2);
    let pr = &h.state().view().aux.pr;
    assert!(pr.pre_roll > 0.0 && pr.count_in > 0);
    echo_has(&mut h, |l| l.pre_roll > 0.0 && l.count_in > 0);
}

/// SPEC-PLAY-010 AC3: the setting reaches the engine and the config file; a song's own value
/// wins.
#[test]
fn rewind_on_stop_reaches_the_engine_and_the_file() {
    let (mut h, path) = harness("rewind", ThemeChoice::Dark);
    assert_eq!(h.state().engine_params().rewind_on_stop, 0.0);
    slider_key(&mut h, "Rewind on stop (s)", egui::Key::ArrowRight, 3);
    let t0 = Instant::now();
    while h.state().engine_params().rewind_on_stop <= 0.0 {
        assert!(t0.elapsed() < Duration::from_secs(20), "not applied");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    file_has(&path, |t| {
        t.contains("[playback]") && t.contains("rewind_on_stop")
    });
    let v = h.state_mut().view_mut();
    v.session.playback.rewind_on_stop_s = 7.0;
    assert!(matches!(
        v.rewind_command(),
        lento_engine::Command::SetRewindOnStop(s) if s == 7.0
    ));
}

#[test]
fn the_nudge_step_sets_the_arrow_nudge() {
    use lento_control::{Action, Sel, plan};
    let (mut h, _) = harness("nudge", ThemeChoice::Dark);
    assert!((h.state().view().aux.nudge_step - 0.01).abs() < 1e-12);
    slider_key(&mut h, "Nudge step (ms)", egui::Key::ArrowRight, 1);
    let step = h.state().view().aux.nudge_step;
    assert!((step - 0.011).abs() < 1e-9, "step {step}");
    let v = h.state_mut().view_mut();
    v.duration = 30.0;
    let c = v.set_region(10.0, 12.0);
    v.note_sent(&c);
    v.aux.sel = Sel::A;
    plan(v, Action::Seek(2.0));
    let a = v.region.unwrap().a().secs();
    assert!((a - 10.011).abs() < 1e-9, "a {a}");
    // Shift stays 100 ms.
    plan(v, Action::Seek(10.0));
    let a = v.region.unwrap().a().secs();
    assert!((a - 10.111).abs() < 1e-9, "a {a}");
}

#[test]
fn panel_widths_save_as_gui_keys() {
    use lento_gui::settings::Change;
    let e = Change::SidebarWidth(300.4).edit();
    assert_eq!((e.section, e.key), ("gui", "sidebar_width"));
    let e = Change::DrawerWidth(420.0).edit();
    assert_eq!((e.section, e.key), ("gui", "drawer_width"));
}
