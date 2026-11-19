// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)]
//! Markers in the window (SPEC-GUI-013 AC1/AC2, SPEC-MARK-001, SPEC-MARK-002): add, rename,
//! move, delete, navigation and the overview click, headless. The song is fed straight to the
//! view (no engine song), so the checks read the app's `View` and its session.

use std::sync::Arc;

use egui::{Event, Modifiers, PointerButton, Pos2, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use slowdown_control::{Action, plan};
use slowdown_engine::{Engine, EngineConfig, PeakPyramid};
use slowdown_gui::App;

const RATE: u32 = 44_100;
const DUR: f64 = 30.0;

fn scene() -> Harness<'static, App> {
    let (engine, rx) = Engine::new(EngineConfig::default()).expect("null engine");
    let mut app = App::new(&egui::Context::default(), engine, rx, None, None);
    let frames = (DUR * f64::from(RATE)) as u64;
    let py = PeakPyramid::new(1, frames);
    py.fill(0, &vec![0.3f32; frames as usize]);
    app.wave_mut().set_song(Arc::new(py), RATE);
    app.view_mut().duration = DUR;
    let mut h = Harness::builder()
        .with_size(egui::vec2(800.0, 420.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run();
    h
}

fn add_at(h: &mut Harness<'_, App>, t: f64) {
    let v = h.state_mut().view_mut();
    v.pos = t;
    plan(v, Action::AddMarker);
    h.run();
}

fn times(h: &mut Harness<'_, App>) -> Vec<f64> {
    h.state()
        .view()
        .session
        .markers
        .iter()
        .map(|m| m.t)
        .collect()
}

/// The detail view's marker diamond for the first marker.
fn diamond(h: &mut Harness<'_, App>, t: f64) -> Pos2 {
    let w = h.state_mut().wave_mut();
    pos2(
        w.detail_rect.left() + w.viewport.x_at(t),
        w.detail_rect.bottom() - 13.0,
    )
}

fn button(h: &Harness<'_, App>, pos: Pos2, pressed: bool) {
    h.event(Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
}

fn click(h: &mut Harness<'_, App>, p: Pos2) {
    h.event(Event::PointerMoved(p));
    h.step();
    button(h, p, true);
    h.step();
    button(h, p, false);
    h.step();
}

#[test]
fn m_adds_a_marker_at_the_playhead_and_marks_the_session_dirty() {
    let mut h = scene();
    h.state_mut().view_mut().pos = 4.0;
    h.key_press(egui::Key::M);
    h.run();
    assert_eq!(times(&mut h), vec![4.0]);
    assert_eq!(h.state().view().session.markers[0].label, "Marker 1");
    assert!(h.state().view().aux.dirty);
}

#[test]
fn double_click_renames() {
    let mut h = scene();
    add_at(&mut h, 10.0);
    let p = diamond(&mut h, 10.0);
    // The harness frame is 0.05 s, inside egui's 0.3 s double-click window.
    h.event(Event::PointerMoved(p));
    h.step();
    for _ in 0..2 {
        button(&h, p, true);
        button(&h, p, false);
        h.step();
    }
    for _ in 0..3 {
        h.step();
    }
    let edit = h.get_by_role(egui::accesskit::Role::TextInput);
    edit.focus();
    h.step();
    h.key_press_modifiers(Modifiers::COMMAND, egui::Key::A);
    h.step();
    h.get_by_role(egui::accesskit::Role::TextInput)
        .type_text("Chorus");
    h.step();
    h.get_by_label("OK").click();
    h.run();
    assert_eq!(h.state().view().session.markers[0].label, "Chorus");
    assert!(h.state().view().aux.dirty);
}

#[test]
fn drag_moves_and_keeps_time_order() {
    let mut h = scene();
    add_at(&mut h, 10.0);
    add_at(&mut h, 20.0);
    let from = diamond(&mut h, 10.0);
    let to = diamond(&mut h, 25.0);
    h.event(Event::PointerMoved(from));
    h.step();
    button(&h, from, true);
    h.step();
    for k in 1..=4 {
        h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 4.0)));
        h.step();
    }
    button(&h, to, false);
    h.run();
    let t = times(&mut h);
    assert_eq!(t.len(), 2);
    assert!(
        (t[0] - 20.0).abs() < 1e-9 && (t[1] - 25.0).abs() < 0.1,
        "{t:?}"
    );
    assert!(h.state().view().aux.dirty);
    // A drag on a marker makes no loop and leaves the playhead alone.
    assert!(h.state().view().region.is_none());
}

#[test]
fn context_menu_deletes() {
    let mut h = scene();
    add_at(&mut h, 10.0);
    let p = diamond(&mut h, 10.0);
    h.event(Event::PointerMoved(p));
    h.step();
    h.event(Event::PointerButton {
        pos: p,
        button: PointerButton::Secondary,
        pressed: true,
        modifiers: Modifiers::NONE,
    });
    h.step();
    h.event(Event::PointerButton {
        pos: p,
        button: PointerButton::Secondary,
        pressed: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
    h.step();
    h.get_by_label("Delete marker").click();
    h.run();
    assert!(times(&mut h).is_empty());
    assert!(h.state().view().aux.dirty);
}

#[test]
fn overview_click_on_a_marker_seeks_to_it() {
    let mut h = scene();
    add_at(&mut h, 10.0);
    let r = h.state_mut().wave_mut().overview_rect;
    // Three points off the marker, inside its grab width.
    let x = r.left() + r.width() * (10.0 / DUR as f32) + 3.0;
    click(&mut h, pos2(x, r.center().y));
    h.run();
    assert!((h.state().view().pos - 10.0).abs() < 1e-6);
}

#[test]
fn navigation_through_the_planner_and_the_half_second_rule() {
    use slowdown_engine::Command;
    let mut h = scene();
    for t in [5.0, 10.0, 20.0] {
        add_at(&mut h, t);
    }
    let v = h.state_mut().view_mut();
    let mut seek = |pos: f64, a: Action| {
        v.pos = pos;
        match plan(v, a).commands.first() {
            Some(Command::Seek { pos }) => Some(pos.secs()),
            _ => None,
        }
    };
    assert_eq!(seek(12.0, Action::PrevMarker), Some(10.0));
    assert_eq!(seek(12.0, Action::NextMarker), Some(20.0));
    // Within 0.5 s after a marker, previous goes to the one before it.
    assert_eq!(seek(10.3, Action::PrevMarker), Some(5.0));
    assert_eq!(seek(10.5, Action::PrevMarker), Some(5.0));
    assert_eq!(seek(10.51, Action::PrevMarker), Some(10.0));
    assert_eq!(seek(5.2, Action::PrevMarker), None);
    assert_eq!(seek(3.0, Action::PrevMarker), None);
    assert_eq!(seek(0.0, Action::GotoMarker(2)), Some(10.0));
    assert_eq!(seek(0.0, Action::GotoMarker(4)), None);
}

#[test]
fn keys_map_to_marker_actions() {
    use slowdown_control::{Code, Key, Mods, gui_map};
    let k = |c, ctrl| {
        gui_map(Key::new(
            Code::Char(c),
            Mods {
                ctrl,
                ..Mods::default()
            },
        ))
    };
    assert_eq!(k('m', false), Some(Action::AddMarker));
    assert_eq!(k(',', false), Some(Action::PrevMarker));
    assert_eq!(k('.', false), Some(Action::NextMarker));
    assert_eq!(k('3', true), Some(Action::GotoMarker(3)));
}

#[test]
fn labels_are_drawn() {
    let mut h = scene();
    add_at(&mut h, 10.0);
    let _ = h.get_by_label("marker Marker 1");
}

/// Needs the software renderer; record with `UPDATE_SNAPSHOTS=1` on the vps.
#[test]
fn snapshot_markers_dark() {
    let (engine, rx) = Engine::new(EngineConfig::default()).expect("null engine");
    let mut app = App::new(&egui::Context::default(), engine, rx, None, None);
    let frames = (DUR * f64::from(RATE)) as u64;
    let py = PeakPyramid::new(1, frames);
    let pcm: Vec<f32> = (0..frames).map(|i| ((i / 700) % 9) as f32 / 12.0).collect();
    py.fill(0, &pcm);
    app.wave_mut().set_song(Arc::new(py), RATE);
    app.set_theme(slowdown_gui::theme::ThemeChoice::Dark);
    let v = app.view_mut();
    v.duration = DUR;
    for (t, l) in [
        (4.0, "Intro"),
        (11.0, "Verse"),
        (11.4, "Hook"),
        (21.0, "Solo"),
    ] {
        v.session.add_marker(t, DUR, Some(l));
    }
    let mut h = Harness::builder()
        .with_size(egui::vec2(800.0, 420.0))
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run();
    h.snapshot("markers_dark");
}
