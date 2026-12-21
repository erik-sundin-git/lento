// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)]
//! Loops by mouse (SPEC-GUI-010, SPEC-LOOP-001 AC2, SPEC-LOOP-031 AC1): pointer drags on the
//! detail view and clicks on the overview, headless. The song is fed straight to the view
//! (no engine song), so the checks read the app's `View`.

use std::sync::Arc;

use egui::{Event, Modifiers, PointerButton, Pos2, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use lento_control::{Action, plan};
use lento_engine::{Engine, EngineConfig, PeakPyramid};
use lento_gui::App;
use lento_types::{TempoGrid, Time};

const RATE: u32 = 44_100;
const DUR: f64 = 30.0;

fn scene() -> Harness<'static, App> {
    scene_dt(1.0 / 4.0)
}

fn scene_dt(dt: f32) -> Harness<'static, App> {
    let (engine, rx) = Engine::new(EngineConfig::default()).expect("null engine");
    let mut app = App::new(&egui::Context::default(), engine, rx, None, None);
    let frames = (DUR * f64::from(RATE)) as u64;
    let py = PeakPyramid::new(1, frames);
    py.fill(0, &vec![0.3f32; frames as usize]);
    app.wave_mut().set_song(Arc::new(py), RATE);
    app.view_mut().duration = DUR;
    let mut h = Harness::builder()
        .with_size(egui::vec2(800.0, 480.0))
        .with_step_dt(dt)
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run();
    h
}

fn button(h: &Harness<'_, App>, pos: Pos2, pressed: bool, m: Modifiers) {
    h.event_modifiers(
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: m,
        },
        m,
    );
}

/// Press at `from`, move to `to` in steps, release.
fn drag(h: &mut Harness<'_, App>, from: Pos2, to: Pos2, m: Modifiers) {
    h.event_modifiers(Event::PointerMoved(from), m);
    h.step();
    button(h, from, true, m);
    h.step();
    for k in 1..=4 {
        h.event_modifiers(
            Event::PointerMoved(from + (to - from) * (k as f32 / 4.0)),
            m,
        );
        h.step();
    }
    button(h, to, false, m);
    h.step();
    h.step();
}

fn detail_pt(h: &mut Harness<'_, App>, x: f32) -> Pos2 {
    let r = h.state_mut().wave_mut().detail_rect;
    pos2(r.left() + x, r.center().y)
}

fn time_at(h: &mut Harness<'_, App>, x: f32) -> f64 {
    h.state_mut().wave_mut().viewport.time_at(x)
}

fn region(h: &mut Harness<'_, App>) -> Option<(f64, f64)> {
    h.state_mut()
        .view_mut()
        .region
        .map(|r| (r.a().secs(), r.b().secs()))
}

fn px(h: &mut Harness<'_, App>) -> f64 {
    h.state_mut().wave_mut().viewport.secs_per_px()
}

#[test]
fn drag_makes_a_loop_at_the_pressed_pixels() {
    let mut h = scene();
    let (p, q) = (detail_pt(&mut h, 200.0), detail_pt(&mut h, 500.0));
    drag(&mut h, p, q, Modifiers::NONE);
    let (a, b) = region(&mut h).expect("loop");
    let one = px(&mut h);
    assert!((a - time_at(&mut h, 200.0)).abs() <= one, "a {a}");
    assert!((b - time_at(&mut h, 500.0)).abs() <= one, "b {b}");
    assert!(h.state_mut().view_mut().looping);
}

#[test]
fn drag_right_to_left_orders_the_edges() {
    let mut h = scene();
    let (p, q) = (detail_pt(&mut h, 500.0), detail_pt(&mut h, 200.0));
    drag(&mut h, p, q, Modifiers::NONE);
    let (a, b) = region(&mut h).expect("loop");
    assert!(a < b);
}

#[test]
fn click_seeks_and_makes_no_loop() {
    let mut h = scene();
    let p = detail_pt(&mut h, 300.0);
    drag(&mut h, p, p + egui::vec2(2.0, 0.0), Modifiers::NONE);
    assert_eq!(region(&mut h), None);
    let want = time_at(&mut h, 300.0);
    let pos = h.state_mut().view_mut().pos;
    assert!(
        (pos - want).abs() <= 3.0 * px(&mut h),
        "pos {pos} want {want}"
    );
}

#[test]
fn flag_drag_moves_one_edge() {
    let mut h = scene();
    let (p, q) = (detail_pt(&mut h, 200.0), detail_pt(&mut h, 500.0));
    drag(&mut h, p, q, Modifiers::NONE);
    let (a0, b0) = region(&mut h).unwrap();
    let xa = h.state_mut().wave_mut().viewport.x_at(a0);
    let from = detail_pt(&mut h, xa + 1.0);
    let to = detail_pt(&mut h, 100.0);
    drag(&mut h, from, to, Modifiers::NONE);
    let (a, b) = region(&mut h).unwrap();
    assert!(
        (a - time_at(&mut h, 100.0)).abs() <= 2.0 * px(&mut h),
        "a {a}"
    );
    assert!((b - b0).abs() < 1e-9);
}

#[test]
fn shift_drag_extends_the_loop() {
    let mut h = scene();
    let (p, q) = (detail_pt(&mut h, 200.0), detail_pt(&mut h, 400.0));
    drag(&mut h, p, q, Modifiers::NONE);
    let (a0, _) = region(&mut h).unwrap();
    let (p, q) = (detail_pt(&mut h, 600.0), detail_pt(&mut h, 650.0));
    drag(&mut h, p, q, Modifiers::SHIFT);
    let (a, b) = region(&mut h).unwrap();
    assert!((a - a0).abs() < 1e-9);
    assert!((b - time_at(&mut h, 650.0)).abs() <= px(&mut h), "b {b}");
}

fn with_grid(h: &mut Harness<'_, App>) {
    // 120 BPM: a beat every 0.5 s.
    h.state_mut().view_mut().aux.grid = Some(TempoGrid::new(120.0, Time::from_secs(0.0), 4).value);
}

fn on_beats((a, b): (f64, f64)) -> bool {
    let k = |t: f64| ((t / 0.5).round() * 0.5 - t).abs() < 1e-6;
    k(a) && k(b)
}

#[test]
fn drag_snaps_to_the_grid_and_ctrl_disables_it() {
    let mut h = scene();
    with_grid(&mut h);
    let (p, q) = (detail_pt(&mut h, 203.0), detail_pt(&mut h, 497.0));
    drag(&mut h, p, q, Modifiers::NONE);
    assert!(on_beats(region(&mut h).unwrap()), "{:?}", region(&mut h));
    let mut h = scene();
    with_grid(&mut h);
    drag(&mut h, p, q, Modifiers::CTRL);
    let (a, b) = region(&mut h).unwrap();
    assert!(!on_beats((a, b)));
    assert!((a - time_at(&mut h, 203.0)).abs() <= px(&mut h));
}

#[test]
fn alt_drag_pans_without_a_loop() {
    let mut h = scene();
    h.state_mut().wave_mut().viewport.zoom_at(0.0, 0.2);
    h.run();
    let start = h.state_mut().wave_mut().viewport.start();
    let (p, q) = (detail_pt(&mut h, 400.0), detail_pt(&mut h, 300.0));
    drag(&mut h, p, q, Modifiers::ALT);
    let now = h.state_mut().wave_mut().viewport.start();
    assert!(now > start, "start {start} -> {now}");
    assert_eq!(region(&mut h), None);
}

#[test]
fn overview_click_seeks() {
    let mut h = scene();
    let r = h.state_mut().wave_mut().overview_rect;
    let p = pos2(r.left() + r.width() / 2.0, r.center().y);
    drag(&mut h, p, p, Modifiers::NONE);
    let pos = h.state_mut().view_mut().pos;
    assert!((pos - DUR / 2.0).abs() < 0.2, "pos {pos}");
    assert_eq!(region(&mut h), None);
}

#[test]
fn bracket_after_a_dragged_loop_starts_a_new_loop() {
    let mut h = scene();
    let (p, q) = (detail_pt(&mut h, 200.0), detail_pt(&mut h, 300.0));
    drag(&mut h, p, q, Modifiers::NONE);
    let (_, b) = region(&mut h).unwrap();
    let v = h.state_mut().view_mut();
    v.pos = b + 2.0;
    let plan = plan(v, Action::SetA);
    assert_eq!(v.region, None, "old loop cleared");
    assert_eq!(v.b, None);
    assert!(!plan.commands.is_empty());
}

#[test]
fn hovering_a_loop_flag_sets_the_resize_cursor() {
    let mut h = scene();
    let (p, q) = (detail_pt(&mut h, 200.0), detail_pt(&mut h, 500.0));
    drag(&mut h, p, q, Modifiers::NONE);
    let (a, _) = region(&mut h).unwrap();
    let xa = h.state_mut().wave_mut().viewport.x_at(a);
    let on = detail_pt(&mut h, xa + 1.0);
    h.event(Event::PointerMoved(on));
    h.step();
    h.step();
    assert_eq!(
        h.output().platform_output.cursor_icon,
        egui::CursorIcon::ResizeHorizontal
    );
    let off = detail_pt(&mut h, 350.0);
    h.event(Event::PointerMoved(off));
    h.step();
    h.step();
    assert_ne!(
        h.output().platform_output.cursor_icon,
        egui::CursorIcon::ResizeHorizontal
    );
}

/// Zooms in (the whole song fits at the start) and parks the pointer over the detail view.
fn zoomed_scene() -> Harness<'static, App> {
    let mut h = scene();
    h.state_mut().wave_mut().viewport.zoom_at(0.0, 0.2);
    let c = detail_pt(&mut h, 400.0);
    h.event(Event::PointerMoved(c));
    h.run();
    h
}

#[test]
fn ctrl_wheel_zooms_about_the_pointer() {
    let mut h = zoomed_scene();
    let before = px(&mut h);
    let t = time_at(&mut h, 400.0);
    h.event_modifiers(
        Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            delta: egui::vec2(0.0, 80.0),
            modifiers: Modifiers::CTRL,
        },
        Modifiers::CTRL,
    );
    h.run();
    assert!(px(&mut h) < before, "zoomed in");
    assert!(
        (time_at(&mut h, 400.0) - t).abs() < 0.05,
        "pointer time kept"
    );
}

#[test]
fn plain_wheel_scrolls_without_zooming() {
    let mut h = zoomed_scene();
    let (before, start) = (px(&mut h), h.state_mut().wave_mut().viewport.start());
    h.event(Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        delta: egui::vec2(0.0, -120.0),
        modifiers: Modifiers::NONE,
    });
    h.run();
    let w = h.state_mut().wave_mut().viewport;
    assert!((w.secs_per_px() - before).abs() < 1e-12, "zoom unchanged");
    assert!(w.start() > start, "scrolled right: {}", w.start());
}

#[test]
fn pinch_zooms_about_the_pointer() {
    let mut h = zoomed_scene();
    let before = px(&mut h);
    let t = time_at(&mut h, 400.0);
    h.event(Event::Zoom(1.5));
    h.run();
    assert!(px(&mut h) < before, "zoomed in");
    assert!(
        (time_at(&mut h, 400.0) - t).abs() < 0.05,
        "pointer time kept"
    );
}

/// A press on a layer above the waveform (a popup, menu or window) is not the waveform's:
/// it neither seeks nor starts a loop (M4-29).
#[test]
#[allow(deprecated)]
fn press_on_a_layer_above_the_waveform_does_nothing() {
    let (engine, rx) = Engine::new(EngineConfig::default()).expect("null engine");
    let mut app = App::new(&egui::Context::default(), engine, rx, None, None);
    let frames = (DUR * f64::from(RATE)) as u64;
    let py = PeakPyramid::new(1, frames);
    py.fill(0, &vec![0.3f32; frames as usize]);
    app.wave_mut().set_song(Arc::new(py), RATE);
    app.view_mut().duration = DUR;
    let clicked = std::rc::Rc::new(std::cell::Cell::new(false));
    let seen = clicked.clone();
    let mut h = Harness::builder()
        .with_size(egui::vec2(800.0, 480.0))
        .build_ui_state(
            move |ui, app: &mut App| {
                app.show(ui);
                let r = app.wave_mut().detail_rect;
                egui::Area::new(egui::Id::new("test_cover"))
                    .fixed_pos(r.center() - egui::vec2(40.0, 15.0))
                    .order(egui::Order::Foreground)
                    .show(ui.ctx(), |ui| {
                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                            if ui.button("Cover button").clicked() {
                                seen.set(true);
                            }
                        });
                    });
            },
            app,
        );
    h.run();
    let before = h.state_mut().view_mut().pos;
    let p = h.get_by_label("Cover button").rect().center();
    drag(&mut h, p, p + egui::vec2(30.0, 0.0), Modifiers::NONE);
    assert_eq!(h.state_mut().view_mut().pos, before, "playhead moved");
    assert_eq!(region(&mut h), None, "loop started");
    h.get_by_label("Cover button").click();
    h.run();
    assert!(clicked.get(), "cover button not clicked");
    assert_eq!(h.state_mut().view_mut().pos, before);
}

fn double_click(h: &mut Harness<'_, App>, p: Pos2) {
    h.event_modifiers(Event::PointerMoved(p), Modifiers::NONE);
    h.step();
    for _ in 0..2 {
        // Press and release in one frame.
        button(h, p, true, Modifiers::NONE);
        button(h, p, false, Modifiers::NONE);
        h.step();
    }
    h.step();
}

/// A scene with a loop at 200..500 px and a lenient double-click delay (the harness's frames
/// are not real time).
fn looped_scene() -> Harness<'static, App> {
    let mut h = scene();
    h.ctx
        .options_mut(|o| o.input_options.max_double_click_delay = 60.0);
    let (p, q) = (detail_pt(&mut h, 200.0), detail_pt(&mut h, 500.0));
    drag(&mut h, p, q, Modifiers::NONE);
    assert!(h.state_mut().view_mut().looping);
    h
}

#[test]
fn double_click_inside_the_loop_toggles_it() {
    let mut h = looped_scene();
    let mid = detail_pt(&mut h, 350.0);
    double_click(&mut h, mid);
    assert!(!h.state_mut().view_mut().looping, "off");
    assert!(region(&mut h).is_some());
}

#[test]
fn double_click_outside_the_loop_does_not_toggle() {
    let mut h = looped_scene();
    let out = detail_pt(&mut h, 650.0);
    double_click(&mut h, out);
    assert!(h.state_mut().view_mut().looping);
}

#[test]
fn flag_tab_is_grabbable() {
    let mut h = scene();
    let (p, q) = (detail_pt(&mut h, 200.0), detail_pt(&mut h, 500.0));
    drag(&mut h, p, q, Modifiers::NONE);
    let (a0, b0) = region(&mut h).unwrap();
    let r = h.state_mut().wave_mut().detail_rect;
    let xa = h.state_mut().wave_mut().viewport.x_at(a0);
    // 12 px right of A's line, 9 px from the top: on the tab, outside the 6 px band.
    let tab = pos2(r.left() + xa + 12.0, r.top() + 9.0);
    h.event(Event::PointerMoved(tab));
    h.step();
    h.step();
    assert_eq!(
        h.output().platform_output.cursor_icon,
        egui::CursorIcon::ResizeHorizontal
    );
    drag(
        &mut h,
        tab,
        pos2(r.left() + 100.0, r.top() + 9.0),
        Modifiers::NONE,
    );
    let (a, b) = region(&mut h).unwrap();
    assert!(a < a0 - 0.5, "a moved: {a} from {a0}");
    assert!((b - b0).abs() < 1e-9);
}
