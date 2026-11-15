// SPDX-License-Identifier: GPL-3.0-or-later
//! Value controls and the practice row (M3-08b): one kittest per gesture, headless.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use slowdown_engine::{Engine, EngineConfig};
use slowdown_gui::App;

fn harness() -> Harness<'static, App> {
    let (engine, rx) = Engine::new(EngineConfig::default()).expect("null engine");
    let ctx = egui::Context::default();
    let app = App::new(&ctx, engine, rx, Some("No audio device".into()), None);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 720.0))
        .with_step_dt(0.02)
        .wgpu()
        .build_ui_state(
            |ui, app: &mut App| {
                app.show(ui);
            },
            app,
        );
    h.run_steps(25);
    h
}

fn speed(h: &Harness<'static, App>) -> f64 {
    h.state().view().speed.percent()
}

fn pitch(h: &Harness<'static, App>) -> (i32, i32) {
    let p = h.state().view().pitch;
    (p.semitones(), p.cents())
}

/// Two quick primary clicks at the centre of the labelled widget.
fn double_click(h: &mut Harness<'static, App>, label: &str) {
    let pos = h.get_by_label(label).rect().center();
    h.event(egui::Event::PointerMoved(pos));
    for (i, pressed) in [true, false, true, false].into_iter().enumerate() {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
        if i == 1 {
            h.step(); // the first click opens the editor, which needs a frame to exist
        }
    }
    h.run_steps(25);
}

/// Clicks the number, types `text` and presses Enter.
fn type_into(h: &mut Harness<'static, App>, name: &str, text: &str) {
    h.get_by_label(&format!("{name} value")).click();
    h.run_steps(25);
    let te = h.get_by_role(egui::Role::TextInput);
    te.focus();
    te.type_text(text);
    h.run_steps(25);
    h.key_press(egui::Key::Enter);
    h.run_steps(25);
}

#[test]
fn typed_speed_syntax() {
    for t in ["75", "75%", "0.75", "0.75x"] {
        let mut h = harness();
        type_into(&mut h, "Speed", t);
        assert_eq!(speed(&h), 75.0, "typed {t}");
    }
}

#[test]
fn typed_speed_is_clamped() {
    let mut h = harness();
    type_into(&mut h, "Speed", "900");
    assert_eq!(speed(&h), 200.0);
    type_into(&mut h, "Speed", "5");
    assert_eq!(speed(&h), 20.0);
}

#[test]
fn plus_minus_and_quick_buttons() {
    let mut h = harness();
    h.get_by_label("Speed up").click();
    h.run_steps(25);
    assert_eq!(speed(&h), 105.0);
    h.get_by_label("Speed down").click();
    h.get_by_label("Speed down").click();
    h.run_steps(25);
    assert_eq!(speed(&h), 95.0);
    h.get_by_label("50%").click();
    h.run_steps(25);
    assert_eq!(speed(&h), 50.0);
    h.get_by_label("75%").click();
    h.run_steps(25);
    assert_eq!(speed(&h), 75.0);
    h.get_by_label("100%").click();
    h.run_steps(25);
    assert_eq!(speed(&h), 100.0);
}

#[test]
fn double_click_resets() {
    let mut h = harness();
    h.get_by_label("75%").click();
    h.run_steps(25);
    double_click(&mut h, "Speed value");
    assert_eq!(speed(&h), 100.0);
}

#[test]
fn arrows_when_focused_and_wheel() {
    let mut h = harness();
    h.get_by_label("Speed value").focus();
    h.run_steps(25);
    h.key_press(egui::Key::ArrowUp);
    h.run_steps(25);
    assert_eq!(speed(&h), 105.0);
    h.key_press(egui::Key::ArrowDown);
    h.key_press(egui::Key::ArrowDown);
    h.run_steps(25);
    assert_eq!(speed(&h), 95.0);
    h.get_by_label("Speed value").hover();
    h.run_steps(25);
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        delta: egui::vec2(0.0, 1.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(25);
    assert_eq!(speed(&h), 100.0);
}

#[test]
fn dragging_the_number_changes_speed_on_the_log_scale() {
    let mut h = harness();
    let c = h.get_by_label("Speed value").rect().center();
    h.event(egui::Event::PointerMoved(c));
    h.run_steps(25);
    h.event(egui::Event::PointerButton {
        pos: c,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(25);
    let to = c + egui::vec2(60.0, 0.0);
    h.event(egui::Event::PointerMoved(to));
    h.run_steps(25);
    h.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(25);
    let s = speed(&h);
    // 60 of 300 points is a fifth of the scale: 100% * 5^(2*0.2).
    assert!((s - 190.5).abs() < 5.0 && s > 100.0, "speed {s}");
}

#[test]
fn badge_shows_only_when_not_default() {
    let mut h = harness();
    assert!(h.query_by_label("not 100%").is_none());
    h.get_by_label("75%").click();
    h.run_steps(25);
    let _ = h.get_by_label("not 100%");
    h.get_by_label("100%").click();
    h.run_steps(25);
    assert!(h.query_by_label("not 100%").is_none());
}

#[test]
fn pitch_semitones_and_cents() {
    let mut h = harness();
    h.get_by_label("Semitones up").click();
    h.get_by_label("Semitones up").click();
    h.run_steps(25);
    assert_eq!(pitch(&h), (2, 0));
    h.get_by_label("Cents down").click();
    h.run_steps(25);
    assert_eq!(pitch(&h), (2, -5));
    assert_eq!(h.get_all_by_label("not 0").count(), 2);
    type_into(&mut h, "Semitones", "-3");
    assert_eq!(pitch(&h), (-3, -5));
    type_into(&mut h, "Cents", "20");
    assert_eq!(pitch(&h), (-3, 20));
    type_into(&mut h, "Semitones", "40");
    assert_eq!(pitch(&h).0, 12);
    // Reset sets semitones and cents to 0 (SPEC-PLAY-030 AC3).
    double_click(&mut h, "Semitones value");
    assert_eq!(pitch(&h), (0, 0));
}

#[test]
fn double_click_on_the_dial_resets_speed() {
    let mut h = harness();
    h.get_by_label("75%").click();
    h.run_steps(5);
    double_click(&mut h, "Speed dial");
    assert!((speed(&h) - 100.0).abs() < 1e-9, "{}", speed(&h));
}

#[test]
fn bpm_typed_and_tap_needs_playback() {
    let mut h = harness();
    type_into(&mut h, "BPM", "96");
    assert_eq!(h.state().view().aux.grid.map(|g| g.bpm()), Some(96.0));
    h.get_by_label("Tap").click();
    h.run_steps(25);
    assert_eq!(h.state().view().msg, "tap tempo while playing");
}

#[test]
fn practice_row_snapshot() {
    let mut h = harness();
    h.get_by_label("75%").click();
    h.run_steps(25);
    h.snapshot("practice_row");
}
