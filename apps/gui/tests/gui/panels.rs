// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)]
//! The window shell (M4-14a, SPEC-GUI-001 `[v1]`, GUI-014, GUI-030): sidebar, drawer, bottom
//! sheet. Snapshots need `VK_DRIVER_FILES=$LAVAPIPE_ICD` (recorded on the vps renderer).

use std::sync::Arc;

use egui::{Event, Modifiers, PointerButton, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use lento_control::{Shell, Tab};
use lento_engine::{Engine, EngineConfig, PeakPyramid};
use lento_gui::App;
use lento_gui::theme::{MIN_CONTROL, ThemeChoice};

const RATE: u32 = 44_100;
const DUR: f64 = 30.0;

fn harness(w: f32, h: f32, choice: ThemeChoice, shell: Shell) -> Harness<'static, App> {
    let (engine, rx) = Engine::new(EngineConfig::default()).expect("null engine");
    let mut app = App::new(&egui::Context::default(), engine, rx, None, None);
    app.set_theme(choice);
    app.set_shell(shell);
    let frames = (DUR * f64::from(RATE)) as u64;
    let py = PeakPyramid::new(1, frames);
    py.fill(0, &vec![0.3f32; frames as usize]);
    app.wave_mut().set_song(Arc::new(py), RATE);
    app.view_mut().duration = DUR;
    let mut h = Harness::builder()
        .with_size(egui::vec2(w, h))
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run();
    h
}

fn open(tab: Tab) -> Shell {
    Shell {
        sidebar: false,
        drawer: true,
        tab,
        trainer_strip: true,
    }
}

/// M4-30: `Ctrl+T` hides and shows the trainer strip under the waveform.
#[test]
fn ctrl_t_hides_and_shows_the_trainer_strip() {
    let mut h = harness(1280.0, 720.0, ThemeChoice::Dark, Shell::default());
    assert!(h.query_by_label("Trainer").is_some());
    h.key_press_modifiers(Modifiers::CTRL, egui::Key::T);
    h.run();
    assert!(!h.state().shell().trainer_strip);
    assert!(h.query_by_label("Trainer").is_none());
    h.key_press_modifiers(Modifiers::CTRL, egui::Key::T);
    h.run();
    assert!(h.state().shell().trainer_strip);
    assert!(h.query_by_label("Trainer").is_some());
}

#[test]
fn keys_toggle_sidebar_and_drawer() {
    let mut h = harness(1280.0, 720.0, ThemeChoice::Dark, Shell::default());
    assert_eq!(h.state().shell(), Shell::default());
    assert!(h.query_by_label("Recent files").is_none());
    h.key_press_modifiers(Modifiers::CTRL, egui::Key::B);
    h.run();
    assert!(h.state().shell().sidebar);
    assert!(h.query_by_label("Recent files").is_some());
    h.key_press_modifiers(Modifiers::CTRL, egui::Key::D);
    h.run();
    assert!(h.state().shell().drawer);
    h.key_press_modifiers(Modifiers::CTRL, egui::Key::D);
    h.run();
    assert!(!h.state().shell().drawer);
}

#[test]
fn drawer_has_four_tabs_and_switches() {
    let mut h = harness(1280.0, 720.0, ThemeChoice::Dark, open(Tab::Loops));
    for l in ["Loops & Markers", "EQ & Mix", "Export"] {
        let _ = h.get_by_label(l);
    }
    h.get_by_label("EQ & Mix").click();
    h.run();
    assert_eq!(h.state().shell().tab, Tab::Eq);
}

#[test]
fn side_drawer_is_on_the_right_and_sheet_at_the_bottom() {
    let h = harness(1280.0, 720.0, ThemeChoice::Dark, open(Tab::Eq));
    let r = h.get_by_label("EQ & Mix").rect();
    assert!(r.left() > 900.0, "{r:?}");
    let h = harness(800.0, 480.0, ThemeChoice::Dark, open(Tab::Eq));
    let r = h.get_by_label("EQ & Mix").rect();
    assert!(r.top() > 120.0 && r.right() <= 800.0, "{r:?}");
}

#[test]
fn tabs_are_at_least_44px_at_both_sizes() {
    for (w, hgt) in [(1280.0, 720.0), (800.0, 480.0)] {
        let h = harness(w, hgt, ThemeChoice::Dark, open(Tab::Loops));
        for l in ["Loops & Markers", "EQ & Mix", "Export"] {
            let r = h.get_by_label(l).rect();
            assert!(
                r.width() >= MIN_CONTROL && r.height() >= MIN_CONTROL,
                "{l} at {w}: {r:?}"
            );
        }
    }
}

#[test]
fn practice_row_fits_at_800() {
    let h = harness(800.0, 480.0, ThemeChoice::Dark, Shell::default());
    for l in ["Tap", "75%"] {
        let r = h.get_by_label(l).rect();
        assert!(r.right() <= 800.0 && r.left() >= 0.0, "{l}: {r:?}");
    }
}
/// Clicks the detail waveform at `frac` of its width and checks the seek lands on the time
/// under the pointer.
fn click_seeks(h: &mut Harness<'static, App>, frac: f32, what: &str) {
    let r = h.state_mut().wave_mut().detail_rect;
    assert!(r.height() > 10.0, "{what}: detail view is {r:?}");
    let p = pos2(r.left() + r.width() * frac, r.top() + 5.0);
    h.event(Event::PointerMoved(p));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton {
            pos: p,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    h.run();
    let want = h.state_mut().wave_mut().viewport.time_at(p.x - r.left());
    let got = h.state().view().pos;
    let one = h.state_mut().wave_mut().viewport.secs_per_px();
    assert!(
        (got - want).abs() <= 3.0 * one,
        "{what}: pos {got} want {want}"
    );
}

/// Clicking the detail waveform seeks to the time under the pointer, with the drawer open.
#[test]
fn drawer_keeps_the_click_mapping() {
    for (w, hgt) in [(1280.0, 720.0), (800.0, 480.0)] {
        let mut h = harness(w, hgt, ThemeChoice::Dark, open(Tab::Loops));
        click_seeks(&mut h, 0.4, &format!("{w}"));
    }
}

/// Toggling the sidebar and the drawer mid-session changes the detail view's width; every
/// click still seeks to the time under the pointer.
#[test]
fn toggling_panels_keeps_the_click_mapping() {
    let mut h = harness(1280.0, 720.0, ThemeChoice::Dark, Shell::default());
    click_seeks(&mut h, 0.3, "closed");
    let steps = [
        (egui::Key::D, 0.7, "drawer open"),
        (egui::Key::B, 0.4, "both open"),
        (egui::Key::D, 0.6, "sidebar only"),
        (egui::Key::B, 0.2, "closed again"),
    ];
    for (key, frac, what) in steps {
        h.key_press_modifiers(Modifiers::CTRL, key);
        h.run();
        click_seeks(&mut h, frac, what);
    }
}

/// The bottom sheet is a layout region: at 800x480 the practice controls and the transport stay
/// clickable below it (SPEC-GUI-001 AC2).
#[test]
fn sheet_leaves_practice_controls_and_transport_clickable() {
    let mut h = harness(800.0, 480.0, ThemeChoice::Dark, open(Tab::Loops));
    let sheet_top = h.get_by_label("Loops & Markers").rect().top();
    for l in ["Play", "75%"] {
        let r = h.get_by_label(l).rect();
        assert!(
            r.top() >= sheet_top,
            "{l} {r:?} not below the sheet {sheet_top}"
        );
    }
    h.get_by_label("75%").click();
    h.run();
    assert_eq!(h.state().view().speed.percent(), 75.0);
    click_seeks(&mut h, 0.5, "sheet open");
}

/// SPEC-GUI-001 AC2 at 800x480: the sheet's tab strip is fully inside the window (M4-14, G12).
#[test]
fn sheet_tabs_are_not_clipped_at_800x480() {
    let mut h = harness(800.0, 480.0, ThemeChoice::Dark, open(Tab::Loops));
    let screen = egui::Rect::from_min_size(pos2(0.0, 0.0), egui::vec2(800.0, 480.0));
    let loops = h.get_by_label("Loops & Markers").rect();
    for l in ["Loops & Markers", "Trainer", "EQ & Mix", "Export"] {
        let r = h.get_by_label(l).rect();
        assert!(screen.contains_rect(r), "{l}: {r:?} outside the window");
        assert!(r.height() >= 20.0, "{l}: {r:?} too short");
    }
    let sheet_top = loops.top();
    let play = h.get_by_label("Play").rect();
    assert!(
        play.top() >= sheet_top,
        "transport {play:?} above the sheet"
    );
    let wave = h.state_mut().wave_mut().detail_rect;
    assert!(
        wave.bottom() <= sheet_top + 1.0,
        "waveform {wave:?} overlaps the tabs {loops:?} play {play:?} sheet {:?}",
        h.get_by_label("Trainer").rect()
    );
}

#[test]
fn sidebar_lists_the_library_sections() {
    let mut h = harness(
        1280.0,
        720.0,
        ThemeChoice::Dark,
        Shell {
            sidebar: true,
            ..Shell::default()
        },
    );
    h.run();
    for l in ["Recent files", "Folders", "Playlists"] {
        let _ = h.get_by_label(l);
    }
}

#[test]
fn panel_state_is_restored_from_config_and_saved() {
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("gui-panels");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.toml");
    std::fs::write(
        &path,
        "[gui]\nsidebar = \"open\"\ndrawer = \"open\"\ndrawer_tab = \"export\"\n",
    )
    .unwrap();
    let (engine, rx) = Engine::new(EngineConfig::default()).unwrap();
    let mut app = App::new(&egui::Context::default(), engine, rx, None, None);
    let flags = lento_config::Overrides {
        config: Some(path.clone()),
        ..Default::default()
    };
    let c = lento_config::load_with(&flags, None, |k| {
        (k == "LENTO_SESSION_DIR").then(|| "/tmp/s".to_owned())
    })
    .unwrap()
    .config;
    let mut c = c;
    c.gui.language = Some("en".into());
    c.gui.first_run_hint = Some(false);
    app.apply_config(&c, Some(path.clone()));
    assert_eq!(
        app.shell(),
        Shell {
            sidebar: true,
            drawer: true,
            tab: Tab::Export,
            trainer_strip: true,
        }
    );
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 720.0))
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run();
    h.key_press_modifiers(Modifiers::CTRL, egui::Key::D);
    h.run();
    // The writer thread saves in the background.
    let mut text = String::new();
    for _ in 0..100 {
        text = std::fs::read_to_string(&path).unwrap();
        if text.contains("drawer = \"closed\"") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(text.contains("drawer = \"closed\""), "{text}");
    assert!(text.contains("drawer_tab = \"export\""), "{text}");
}

fn snap(w: f32, hgt: f32, choice: ThemeChoice, name: &str) {
    harness(w, hgt, choice, open(Tab::Eq)).snapshot(name);
}

#[test]
fn snapshot_drawer_dark() {
    snap(1280.0, 720.0, ThemeChoice::Dark, "drawer_dark");
}

#[test]
fn snapshot_drawer_light() {
    snap(1280.0, 720.0, ThemeChoice::Light, "drawer_light");
}

#[test]
fn snapshot_drawer_high_contrast() {
    snap(
        1280.0,
        720.0,
        ThemeChoice::HighContrast,
        "drawer_high_contrast",
    );
}

#[test]
fn snapshot_sheet_dark() {
    snap(800.0, 480.0, ThemeChoice::Dark, "sheet_dark");
}

#[test]
fn snapshot_sheet_light() {
    snap(800.0, 480.0, ThemeChoice::Light, "sheet_light");
}

#[test]
fn snapshot_sheet_high_contrast() {
    snap(
        800.0,
        480.0,
        ThemeChoice::HighContrast,
        "sheet_high_contrast",
    );
}

#[test]
fn user_eq_presets_load_from_the_config_and_a_store_reaches_the_file() {
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("gui-presets");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.toml");
    std::fs::write(
        &path,
        "[eq.presets.2]\nname = \"Warm\"\npreamp_db = -1.5\nbands = [3,2,1,0,0,0,0,0,0,0]\n",
    )
    .unwrap();
    let (engine, rx) = Engine::new(EngineConfig::default()).unwrap();
    let mut app = App::new(&egui::Context::default(), engine, rx, None, None);
    let flags = lento_config::Overrides {
        config: Some(path.clone()),
        ..Default::default()
    };
    let c = lento_config::load_with(&flags, None, |k| {
        (k == "LENTO_SESSION_DIR").then(|| "/tmp/s".to_owned())
    })
    .unwrap()
    .config;
    let mut c = c;
    c.gui.first_run_hint = Some(false);
    app.apply_config(&c, Some(path.clone()));
    let p = app.view().aux.mix.presets[1].clone().unwrap();
    assert_eq!(
        (p.name.as_str(), p.preamp_db, p.bands[0]),
        ("Warm", -1.5, 3.0)
    );
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 720.0))
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run();
    h.key_press_modifiers(Modifiers::CTRL | Modifiers::ALT, egui::Key::Num3);
    h.run();
    let mut text = String::new();
    for _ in 0..100 {
        text = std::fs::read_to_string(&path).unwrap();
        if text.contains("[eq.presets.3]") {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(
        text.contains("[eq.presets.3]") && text.contains("[eq.presets.2]"),
        "{text}"
    );
}
