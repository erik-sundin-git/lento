// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)]
//! The EQ & Mix panel (M4-15; SPEC-GUI-014, SPEC-DSP-010..012, SPEC-PLAY-050..052,
//! SPEC-DSP-030 AC4). Controls are checked against a null engine's params; snapshots need
//! `VK_DRIVER_FILES=$LAVAPIPE_ICD` (recorded on the vps renderer).

use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use lento_control::{Pitch, Shell, Speed, Tab, View};
use lento_engine::{ChannelMode, EQ_PRESETS, Engine, EngineConfig, Params};
use lento_gui::App;
use lento_gui::mix_panel;
use lento_gui::theme::{Theme, ThemeChoice};
use lento_session::Session;

struct State {
    view: View,
    engine: Engine,
    gr: f32,
}

fn harness(gr: f32) -> Harness<'static, State> {
    let (engine, _rx) = Engine::new(EngineConfig::default()).unwrap();
    let state = State {
        view: lento_control::new_view(Session::default(), Speed::NORMAL, Pitch::ZERO),
        engine,
        gr,
    };
    let mut h = Harness::builder()
        .with_size(egui::vec2(360.0, 900.0))
        .wgpu()
        .build_ui_state(
            |ui, s: &mut State| {
                let t = Theme::Dark.tokens();
                mix_panel::show_with(ui, &mut s.view, &s.engine, &t, s.gr);
            },
            state,
        );
    h.run();
    h
}

fn params(h: &Harness<'static, State>) -> Params {
    h.state().engine.snapshot().params
}

/// Steps until the engine's params satisfy `f`.
fn until(h: &mut Harness<'static, State>, what: &str, f: impl Fn(&Params) -> bool) {
    let end = Instant::now() + Duration::from_secs(5);
    while !f(&params(h)) {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn bypass_buttons_reach_the_engine_and_keep_the_band_values() {
    let mut h = harness(0.0);
    h.get_by_label("Presets").click();
    h.run();
    h.get_by_label("Bass boost").click();
    h.run();
    h.get_by_label("EQ on").click();
    h.run();
    until(&mut h, "EQ bypass", |p| p.eq.bypass);
    assert_eq!(h.state().view.eq().bands, EQ_PRESETS[1].bands, "bands kept");
    assert_eq!(params(&h).eq.bands, EQ_PRESETS[1].bands);
    h.get_by_label("Bypass all").click();
    h.run();
    until(&mut h, "process bypass", |p| p.bypass);
}

#[test]
fn preset_menu_applies_the_six_builtins() {
    let mut h = harness(0.0);
    for p in &EQ_PRESETS {
        h.get_by_label("Presets").click();
        h.run();
        h.get_by_label(p.name).click();
        h.run();
        let (bands, pre) = (p.bands, p.preamp_db);
        until(&mut h, p.name, |q| {
            q.eq.bands == bands && q.eq.preamp_db == pre
        });
        assert_eq!(h.state().view.eq().bands, p.bands, "{}", p.name);
    }
}

#[test]
fn user_slot_stores_and_recalls_through_the_menu() {
    let mut h = harness(0.0);
    h.get_by_label("Presets").click();
    h.run();
    h.get_by_label("Bass cut").click();
    h.run();
    h.get_by_label("Presets").click();
    h.run();
    h.get_by_label("Store 2").click();
    h.run();
    assert!(h.state().view.aux.mix.presets[1].is_some());
    h.get_by_label("Presets").click();
    h.run();
    h.get_by_label("Flat").click();
    h.run();
    h.get_by_label("Presets").click();
    h.run();
    h.get_by_label_contains("2: Preset 2").click();
    h.run();
    until(&mut h, "recall", |p| p.eq.bands == EQ_PRESETS[2].bands);
}

#[test]
fn channel_modes_balance_volume_limiter_and_mono() {
    let mut h = harness(0.0);
    h.get_by_label("left").click();
    h.run();
    until(&mut h, "left", |p| p.channel_mode == ChannelMode::Left);
    h.get_by_label("Mono processing").click();
    h.run();
    until(&mut h, "mono processing", |p| p.mono);
    h.get_by_label("Limiter").click();
    h.run();
    until(&mut h, "limiter off", |p| !p.limiter);
    // Volume steps by 1 dB and stops at +12 dB (PLAY-050 AC1).
    for _ in 0..14 {
        h.get_by_label("Volume up").click();
        h.run();
    }
    until(&mut h, "+12 dB", |p| p.volume_db == 12.0);
    h.get_by_label("Balance up").click();
    h.run();
    until(&mut h, "balance", |p| p.balance == 10.0);
    h.get_by_label("Preamp down").click();
    h.run();
    until(&mut h, "preamp", |p| p.eq.preamp_db == -0.5);
}

/// SPEC-PLAY-030 AC6: the formant switch reaches the engine and the session.
#[test]
fn the_formant_checkbox_reaches_the_engine_and_the_session() {
    let mut h = harness(0.0);
    assert!(h.state().view.session.playback.formant, "on by default");
    h.get_by_label("Formant preservation").click();
    h.run();
    until(&mut h, "formant off", |p| !p.formant);
    assert!(!h.state().view.session.playback.formant);
    h.get_by_label("Formant preservation").click();
    h.run();
    until(&mut h, "formant", |p| p.formant);
}

#[test]
fn a_band_slider_moves_with_the_keyboard_and_resets_on_double_click() {
    let mut h = harness(0.0);
    let band = h.get_by_label("1 kHz");
    band.focus();
    h.run();
    h.key_press(egui::Key::ArrowUp);
    h.run();
    let after = h.state().view.eq().bands[5];
    assert!(after > 0.0 && after <= 1.0, "band 1 kHz is {after}");
    until(&mut h, "band", |p| p.eq.bands[5] == after);
    let pos = h.get_by_label("1 kHz").rect().center();
    h.event(egui::Event::PointerMoved(pos));
    for pressed in [true, false, true, false] {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run();
    assert_eq!(h.state().view.eq().bands[5], 0.0);
}

#[test]
fn the_meter_shows_the_given_gain_reduction_and_the_clip_light_lights_above_6_db() {
    let h = harness(3.5);
    let _ = h.get_by_label("Gain reduction 3.5 dB");
    let _ = h.get_by_label("Clip: off");
    let h = harness(7.0);
    let _ = h.get_by_label("Gain reduction 7.0 dB");
    let _ = h.get_by_label("Clip: on");
}

fn drawer_harness(w: f32, hgt: f32, choice: ThemeChoice) -> Harness<'static, App> {
    let (engine, rx) = Engine::new(EngineConfig::default()).unwrap();
    let mut app = App::new(&egui::Context::default(), engine, rx, None, None);
    app.set_theme(choice);
    app.set_shell(Shell {
        sidebar: false,
        drawer: true,
        tab: Tab::Eq,
        trainer_strip: true,
    });
    let mut h = Harness::builder()
        .with_size(egui::vec2(w, hgt))
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run();
    h
}

fn snapshot(name: &str, c: ThemeChoice) {
    let mut h = drawer_harness(1280.0, 720.0, c);
    let _ = h.get_by_label("Presets");
    let _ = h.get_by_label("Limiter");
    h.snapshot(name);
}

#[test]
fn snapshot_dark() {
    snapshot("mix_dark", ThemeChoice::Dark);
}

#[test]
fn snapshot_light() {
    snapshot("mix_light", ThemeChoice::Light);
}

#[test]
fn snapshot_high_contrast() {
    snapshot("mix_high_contrast", ThemeChoice::HighContrast);
}

#[test]
fn panel_is_in_the_bottom_sheet_at_800() {
    let h = drawer_harness(800.0, 480.0, ThemeChoice::Dark);
    let _ = h.get_by_label("Presets");
}
