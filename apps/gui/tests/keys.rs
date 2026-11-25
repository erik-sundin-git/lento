// SPDX-License-Identifier: GPL-3.0-or-later
//! Keyboard shortcuts (M3-09, SPEC-GUI-020): kittest, headless. Snapshots need
//! `VK_DRIVER_FILES=$LAVAPIPE_ICD` and are recorded on the vps renderer.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use slowdown_engine::{Engine, EngineConfig};
use slowdown_gui::App;

struct State {
    app: App,
    text: String,
    focus_text: bool,
}

fn harness(focus_text: bool) -> Harness<'static, State> {
    let (engine, rx) = Engine::new(EngineConfig::default()).expect("null engine");
    let ctx = egui::Context::default();
    let app = App::new(&ctx, engine, rx, Some("No audio device".into()), None);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 720.0))
        .wgpu()
        .build_ui_state(
            |ui, s: &mut State| {
                if s.focus_text {
                    // A blinking cursor repaints forever, which `Harness::run` rejects.
                    ui.ctx()
                        .all_styles_mut(|st| st.visuals.text_cursor.blink = false);
                    ui.add(egui::TextEdit::singleline(&mut s.text).id_salt("t"))
                        .labelled_by(ui.label("Name").id)
                        .request_focus();
                }
                s.app.show(ui);
            },
            State {
                app,
                text: String::new(),
                focus_text,
            },
        );
    h.step();
    h.step();
    h
}

fn speed(h: &Harness<'static, State>) -> f64 {
    h.state().app.view().speed.percent()
}

#[test]
fn speed_keys_step_the_view() {
    let mut h = harness(false);
    assert_eq!(speed(&h), 100.0);
    h.key_press(egui::Key::Equals);
    h.step();
    assert_eq!(speed(&h), 105.0);
    h.key_press_modifiers(egui::Modifiers::SHIFT, egui::Key::Minus);
    h.step();
    assert_eq!(speed(&h), 104.0);
    h.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::Num0);
    h.step();
    assert_eq!(speed(&h), 100.0);
}

#[test]
fn no_shortcuts_while_a_text_field_has_focus() {
    let mut h = harness(true);
    h.key_press(egui::Key::Equals);
    h.step();
    assert_eq!(speed(&h), 100.0);
    assert!(!h.state().app.help_open());
}

#[test]
fn ctrl_comma_opens_settings() {
    let mut h = harness(false);
    assert!(!h.state().app.settings_open());
    h.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::Comma);
    h.step();
    assert!(h.state().app.settings_open());
}

#[test]
fn question_mark_opens_help_and_escape_closes_it() {
    let mut h = harness(false);
    h.key_press(egui::Key::Questionmark);
    h.step();
    h.step();
    assert!(h.state().app.help_open());
    h.snapshot("help_overlay_dark");
    h.key_press(egui::Key::Escape);
    h.step();
    h.step();
    assert!(!h.state().app.help_open());
}

#[test]
fn a_focused_button_does_not_block_shortcuts() {
    let mut h = harness(false);
    h.get_by_label("75%").click();
    h.step();
    h.get_by_label("75%").focus();
    h.step();
    h.key_press(egui::Key::Equals);
    h.step();
    assert_eq!(speed(&h), 80.0);
}

#[test]
fn tab_selects_a_loop_edge_and_leaves_no_widget_focused() {
    let mut h = harness(false);
    h.key_press(egui::Key::Tab);
    h.step();
    assert!(h.ctx.memory(|m| m.focused()).is_none());
    h.key_press(egui::Key::Equals);
    h.step();
    assert_eq!(speed(&h), 105.0);
}

#[test]
fn ctrl_equals_and_minus_zoom_about_the_playhead() {
    let mut h = harness(false);
    let w = h.state_mut().app.wave_mut();
    w.viewport.set_duration(60.0);
    w.viewport.set_width(800.0);
    w.viewport.zoom_at(0.0, 0.25);
    w.playhead = 5.0;
    let px0 = w.viewport.secs_per_px();
    h.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::Equals);
    h.step();
    let w = h.state_mut().app.wave_mut();
    let px1 = w.viewport.secs_per_px();
    assert!(px1 < px0, "zoomed in");
    h.key_press_modifiers(egui::Modifiers::CTRL, egui::Key::Minus);
    h.step();
    let w = h.state_mut().app.wave_mut();
    assert!(w.viewport.secs_per_px() > px1, "zoomed out");
    // The speed keys are untouched.
    assert_eq!(speed(&h), 100.0);
}
