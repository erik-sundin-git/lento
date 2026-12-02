// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)]
//! Stage mode (M4-19, SPEC-GUI-003): F11 / Esc, 64 px targets, the waveform and keys as in the
//! normal view, and the layout restored on leaving. Headless; snapshots need software Vulkan.

use std::sync::Arc;

use egui::{Event, Modifiers, PointerButton, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use lento_control::Shell;
use lento_engine::{Engine, EngineConfig, PeakPyramid};
use lento_gui::App;
use lento_gui::theme::ThemeChoice;

const RATE: u32 = 44_100;
const DUR: f64 = 30.0;

fn scene(choice: ThemeChoice) -> Harness<'static, App> {
    let (engine, rx) = Engine::new(EngineConfig::default()).expect("null engine");
    let mut app = App::new(&egui::Context::default(), engine, rx, None, None);
    let frames = (DUR * f64::from(RATE)) as u64;
    let py = PeakPyramid::new(1, frames);
    py.fill(0, &vec![0.3f32; frames as usize]);
    app.wave_mut().set_song(Arc::new(py), RATE);
    app.view_mut().duration = DUR;
    app.set_theme(choice);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 720.0))
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run();
    h
}

fn press(h: &mut Harness<'static, App>, k: egui::Key) {
    h.key_press(k);
    h.step();
    h.step();
}

fn click_at(h: &mut Harness<'static, App>, x: f32) {
    let r = h.state_mut().wave_mut().detail_rect;
    let p = pos2(r.left() + x, r.center().y);
    h.event(Event::PointerMoved(p));
    h.step();
    for pressed in [true, false] {
        h.event_modifiers(
            Event::PointerButton {
                pos: p,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            },
            Modifiers::NONE,
        );
        h.step();
    }
    h.step();
}

#[test]
fn f11_enters_and_esc_leaves_and_the_layout_comes_back() {
    let mut h = scene(ThemeChoice::Dark);
    let shell = Shell {
        sidebar: true,
        drawer: true,
        ..Shell::default()
    };
    h.state_mut().set_shell(shell);
    h.step();
    assert!(h.query_by_label("Recent files").is_some());
    press(&mut h, egui::Key::F11);
    assert!(h.state().stage_on());
    assert!(h.query_by_label("Recent files").is_none());
    assert_eq!(h.state().shell(), shell, "the saved shell is untouched");
    press(&mut h, egui::Key::Escape);
    assert!(!h.state().stage_on());
    assert!(h.query_by_label("Recent files").is_some());
    press(&mut h, egui::Key::F11);
    press(&mut h, egui::Key::F11);
    assert!(!h.state().stage_on());
}

#[test]
fn esc_does_not_enter_and_help_keeps_its_esc() {
    let mut h = scene(ThemeChoice::Dark);
    press(&mut h, egui::Key::Escape);
    assert!(!h.state().stage_on());
    press(&mut h, egui::Key::F11);
    press(&mut h, egui::Key::Questionmark);
    assert!(h.state().help_open());
    press(&mut h, egui::Key::Escape);
    assert!(!h.state().help_open());
    assert!(h.state().stage_on(), "Esc closed the help only");
}

#[test]
fn every_target_is_at_least_64px() {
    let mut h = scene(ThemeChoice::Dark);
    press(&mut h, egui::Key::F11);
    for l in [
        "Go to start",
        "Back 2 s",
        "Play",
        "Forward 2 s",
        "Go to end",
        "Loop",
    ] {
        let r = h.get_by_label(l).rect();
        assert!(r.width() >= 64.0 && r.height() >= 64.0, "{l}: {r:?}");
    }
}

#[test]
fn waveform_and_loop_keys_work_in_stage_mode() {
    let mut h = scene(ThemeChoice::Dark);
    press(&mut h, egui::Key::F11);
    click_at(&mut h, 300.0);
    let t1 = h.state().view().pos;
    assert!(t1 > 0.0, "click seeks");
    press(&mut h, egui::Key::OpenBracket);
    click_at(&mut h, 600.0);
    press(&mut h, egui::Key::CloseBracket);
    let v = h.state().view();
    let r = v.region.expect("A and B make a loop");
    assert!(r.b().secs() > r.a().secs());
    assert!((r.a().secs() - t1).abs() < 0.5);
}

#[test]
fn snapshot_dark() {
    let mut h = scene(ThemeChoice::Dark);
    press(&mut h, egui::Key::F11);
    h.snapshot("stage_dark");
}

#[test]
fn snapshot_light() {
    let mut h = scene(ThemeChoice::Light);
    press(&mut h, egui::Key::F11);
    h.snapshot("stage_light");
}

#[test]
fn snapshot_high_contrast() {
    let mut h = scene(ThemeChoice::HighContrast);
    press(&mut h, egui::Key::F11);
    h.snapshot("stage_high_contrast");
}

/// M4-14 polish: at 800x480 the time readout fits, and with the sheet open the detail
/// waveform keeps a usable height.
#[test]
fn narrow_window_readout_fits_and_the_waveform_is_tall_enough_with_the_sheet() {
    let (engine, rx) = Engine::new(EngineConfig::default()).expect("null engine");
    let mut app = App::new(&egui::Context::default(), engine, rx, None, None);
    app.view_mut().duration = DUR;
    app.set_shell(Shell {
        drawer: true,
        ..Shell::default()
    });
    let mut h = Harness::builder()
        .with_size(egui::vec2(800.0, 480.0))
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run();
    let r = h.get_by_label("0:00.000 / 0:30.000").rect();
    assert!(r.right() <= 800.0, "readout clipped: {r:?}");
    let wave = h.state_mut().wave_mut().detail_rect;
    assert!(wave.height() >= 90.0, "detail waveform {}", wave.height());
}

/// M4-19 backlog (G13): the sidebar and drawer keys do nothing on stage.
#[test]
fn ctrl_b_and_ctrl_d_are_inert_in_stage_mode() {
    let mut h = scene(ThemeChoice::Dark);
    let before = h.state().shell();
    press(&mut h, egui::Key::F11);
    for k in [egui::Key::B, egui::Key::D] {
        h.key_press_modifiers(Modifiers::CTRL, k);
        h.step();
        h.step();
    }
    assert!(h.state().stage_on());
    assert_eq!(h.state().shell(), before);
    press(&mut h, egui::Key::Escape);
    assert!(!h.state().stage_on());
    assert_eq!(h.state().shell(), before, "nothing was queued for later");
}

/// M4-19 backlog (G13): Esc belongs to the settings window while it is open.
#[test]
fn esc_is_ignored_with_settings_open() {
    let mut h = scene(ThemeChoice::Dark);
    press(&mut h, egui::Key::F11);
    h.state_mut().open_settings();
    h.run();
    press(&mut h, egui::Key::Escape);
    assert!(h.state().stage_on(), "Esc must not leave stage mode");
}

/// M4-19 backlog (G13): the active loop's name is part of the stage readout.
#[test]
fn the_loop_name_is_shown_in_stage_mode() {
    let mut h = scene(ThemeChoice::Dark);
    let s = &mut h.state_mut().view_mut().session;
    let id = s.save_loop(2.0, 8.0, DUR, Some("Verse solo"), None, false);
    s.active_loop = Some(id);
    press(&mut h, egui::Key::F11);
    h.run();
    let _ = h.get_by_label("Verse solo");
}
