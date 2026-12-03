// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)]
//! The Loops & Markers tab (M4-16a; SPEC-GUI-013 AC4, SPEC-MARK-002 AC3, SPEC-GUI-010 AC6).

use egui::Modifiers;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use lento_control::{Shell, Tab};
use lento_engine::{Engine, EngineConfig};
use lento_gui::App;
use lento_gui::theme::ThemeChoice;

fn harness(w: f32, h: f32, choice: ThemeChoice) -> Harness<'static, App> {
    let (engine, rx) = Engine::new(EngineConfig::default()).expect("null engine");
    let mut app = App::new(&egui::Context::default(), engine, rx, None, None);
    app.set_theme(choice);
    app.set_shell(Shell {
        sidebar: false,
        drawer: true,
        tab: Tab::Loops,
        trainer_strip: true,
    });
    let v = app.view_mut();
    v.duration = 60.0;
    let c = v.set_region(10.0, 14.0);
    v.note_sent(&c);
    v.save_loop_named("Riff");
    v.session.loops[0].trainer_reached = Some(0.85);
    v.session.loops[0].personal_best = Some(0.9);
    v.session.add_marker(4.0, 60.0, Some("Intro"));
    v.session.add_marker(20.0, 60.0, Some("Chorus"));
    v.session.add_marker(40.0, 60.0, Some("Outro"));
    v.aux.dirty = false;
    let mut h = Harness::builder()
        .with_size(egui::vec2(w, h))
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run();
    h
}

fn region(h: &Harness<'static, App>) -> Option<(f64, f64)> {
    let r = h.state().view().region?;
    Some((r.a().secs(), r.b().secs()))
}

#[test]
fn lists_loops_and_markers_with_progress_and_best() {
    let h = harness(1280.0, 1300.0, ThemeChoice::Dark);
    let _ = h.get_by_label("reached 85 %, best 90 %");
    assert_eq!(h.get_all_by_label("Loop to next").count(), 3);
}

#[test]
fn loop_to_next_marker_makes_the_loop() {
    let mut h = harness(1280.0, 1300.0, ThemeChoice::Dark);
    let mut nodes: Vec<_> = h.get_all_by_label("Loop to next").collect();
    nodes.sort_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y));
    nodes[0].click();
    h.run();
    assert_eq!(region(&h), Some((4.0, 20.0)));
}

#[test]
fn shift_click_on_two_markers_makes_the_loop() {
    let mut h = harness(1280.0, 1300.0, ThemeChoice::Dark);
    h.get_by_label("#3").click_modifiers(Modifiers::SHIFT);
    h.run();
    assert_eq!(region(&h), Some((10.0, 14.0)), "one pick changes nothing");
    h.get_by_label("#2").click_modifiers(Modifiers::SHIFT);
    h.run();
    assert_eq!(region(&h), Some((20.0, 40.0)));
}

#[test]
fn deleting_through_the_drawer_marks_the_session_changed() {
    let mut h = harness(1280.0, 1300.0, ThemeChoice::Dark);
    h.get_all_by_label("Delete").next().unwrap().click();
    h.run();
    assert!(h.state().view().session.loops.is_empty());
    assert!(h.state().view().aux.dirty, "the autosave sees it");
}

#[test]
fn helpers_and_undo_through_the_buttons() {
    let mut h = harness(1280.0, 1300.0, ThemeChoice::Dark);
    h.get_by_label("Double").click();
    h.run();
    assert_eq!(region(&h), Some((10.0, 18.0)));
    h.get_by_label("Shift >").click();
    h.run();
    assert_eq!(region(&h), Some((18.0, 26.0)));
    h.get_by_label("B to end").click();
    h.run();
    assert_eq!(region(&h), Some((18.0, 60.0)));
    for want in [(18.0, 26.0), (10.0, 18.0), (10.0, 14.0)] {
        h.get_by_label("Undo").click();
        h.run();
        assert_eq!(region(&h), Some(want));
    }
    h.get_by_label("Redo").click();
    h.run();
    assert_eq!(region(&h), Some((10.0, 18.0)));
}

fn until(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t0 = std::time::Instant::now();
    while !ok(h.state()) {
        assert!(t0.elapsed().as_secs() < 20, "timed out: {what}");
        h.step();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// Types `text` into the drag value with this label (click = edit mode, Enter commits).
fn type_value(h: &mut Harness<'static, App>, label: &str, text: &str) {
    let n = h.get_by_role_and_label(egui::accesskit::Role::SpinButton, label);
    n.click();
    h.run();
    h.key_press_modifiers(Modifiers::COMMAND, egui::Key::A);
    h.event(egui::Event::Text(text.into()));
    h.key_press(egui::Key::Enter);
    h.run();
}

/// SPEC-LOOP-011 AC1: "= loop length" is resolved from the loop and follows it.
#[test]
fn the_gap_can_equal_the_loop_length_and_follows_the_loop() {
    use lento_engine::GapLen;
    let mut h = harness(1280.0, 1300.0, ThemeChoice::Dark);
    h.get_by_label("= loop length").click();
    h.run();
    assert!(h.state().view().aux.pr.gap_loop);
    let gap = |a: &App| match a.loop_echo().and_then(|l| l.gap) {
        Some(GapLen::Seconds(s)) => Some(s),
        _ => None,
    };
    until(&mut h, "gap 4 s", |a| {
        gap(a).is_some_and(|s| (s - 4.0).abs() < 1e-6)
    });
    h.get_by_label("Double").click();
    h.run();
    until(&mut h, "gap 8 s", |a| {
        gap(a).is_some_and(|s| (s - 8.0).abs() < 1e-6)
    });
}

/// SPEC-LOOP-013 AC1/AC2: the delay and the loop count are set in the drawer.
#[test]
fn start_delay_and_loop_count_are_set_in_the_drawer() {
    let mut h = harness(1280.0, 1300.0, ThemeChoice::Dark);
    type_value(&mut h, "Start delay (s)", "3");
    until(&mut h, "delay", |a| a.engine_params().start_delay == 3.0);
    type_value(&mut h, "Loop count (0: endless)", "4");
    assert_eq!(h.state().view().aux.pr.loop_count, Some(4));
    type_value(&mut h, "Loop count (0: endless)", "0");
    assert_eq!(h.state().view().aux.pr.loop_count, None);
}

#[test]
fn ctrl_z_and_ctrl_shift_z_undo_and_redo() {
    let mut h = harness(1280.0, 1300.0, ThemeChoice::Dark);
    h.get_by_label("Halve").click();
    h.run();
    assert_eq!(region(&h), Some((10.0, 12.0)));
    h.key_press_modifiers(Modifiers::COMMAND, egui::Key::Z);
    h.run();
    assert_eq!(region(&h), Some((10.0, 14.0)));
    h.key_press_modifiers(Modifiers::COMMAND | Modifiers::SHIFT, egui::Key::Z);
    h.run();
    assert_eq!(region(&h), Some((10.0, 12.0)));
}

#[test]
fn snapshot_dark() {
    harness(1280.0, 720.0, ThemeChoice::Dark).snapshot("loops_panel_dark");
}

#[test]
fn snapshot_sheet() {
    harness(800.0, 480.0, ThemeChoice::Light).snapshot("loops_sheet_light");
}
