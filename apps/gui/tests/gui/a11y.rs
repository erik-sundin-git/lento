// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)]
//! Screen-reader nodes (SPEC-GUI-031, M6-06), found through the AccessKit tree.

use std::sync::Arc;

use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use lento_engine::{Engine, EngineConfig, PeakPyramid};
use lento_gui::App;

const RATE: u32 = 44_100;

fn scene(setup: impl FnOnce(&mut lento_gui::waveform::WaveView)) -> Harness<'static, App> {
    let frames = u64::from(RATE) * 30;
    let py = PeakPyramid::new(1, frames);
    let pcm: Vec<f32> = (0..frames).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
    assert_eq!(py.fill(0, &pcm), frames);
    let (engine, rx) = Engine::new(EngineConfig::default()).expect("null engine");
    let mut app = App::new(&egui::Context::default(), engine, rx, None, None);
    app.wave_mut().set_song(Arc::new(py), RATE);
    let mut h = Harness::builder()
        .with_size(egui::vec2(800.0, 480.0))
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run();
    setup(h.state_mut().wave_mut());
    h.run();
    h
}

#[test]
fn waveform_is_a_named_slider_with_the_position_as_text() {
    let h = scene(|w| w.playhead = 9.0);
    let n = h.get_by_label("Waveform");
    assert_eq!(n.accesskit_node().role(), Role::Slider);
    assert_eq!(
        n.accesskit_node().value().as_deref(),
        Some("0:09.000 of 0:30.000")
    );
}

#[test]
fn playhead_and_loop_handles_have_names_and_time_values() {
    let h = scene(|w| {
        w.playhead = 9.0;
        w.loop_ab = Some((7.5, 12.0));
    });
    for (name, text) in [
        ("Playhead", "0:09.000"),
        ("Loop A", "0:07.500"),
        ("Loop B", "0:12.000"),
    ] {
        let n = h.get_by_label(name);
        assert_eq!(n.accesskit_node().value().as_deref(), Some(text), "{name}");
    }
}

#[test]
fn loop_handles_are_absent_without_a_loop() {
    let h = scene(|w| w.loop_ab = None);
    let _ = h.get_by_label("Playhead");
    assert!(h.query_by_label("Loop A").is_none());
    assert!(h.query_by_label("Loop B").is_none());
}

#[test]
fn transport_buttons_have_names() {
    let h = scene(|_| {});
    for name in [
        "Go to start",
        "Back 2 s",
        "Play",
        "Forward 2 s",
        "Go to end",
        "Set A",
        "Set B",
        "Loop",
        "Count-in",
    ] {
        assert_eq!(
            h.get_by_label(name).accesskit_node().role(),
            Role::Button,
            "{name}"
        );
    }
}

#[test]
fn stem_rows_have_named_faders_and_mute_solo_buttons() {
    let d = tempfile::tempdir().unwrap();
    let mut h = super::stems_panel::scene(d.path(), super::stems_panel::fake(d.path(), 3));
    super::stems_panel::split(&mut h);
    let faders = h.get_all_by_label_contains(" fader").count();
    assert_eq!(faders, 3);
    for f in h.get_all_by_label_contains(" fader") {
        assert_eq!(f.accesskit_node().role(), Role::Slider);
        assert!(f.accesskit_node().value().is_some());
    }
    assert_eq!(h.get_all_by_label_contains("Mute ").count(), 3);
    assert_eq!(h.get_all_by_label_contains("Solo ").count(), 3);
}
