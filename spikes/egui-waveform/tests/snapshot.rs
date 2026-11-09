// SPDX-License-Identifier: GPL-3.0-or-later
//! egui_kittest: headless interaction + wgpu snapshot of the waveform widget.

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use egui_waveform::peaks::{Pyramid, Synth, build_progressively};
use egui_waveform::widget::{WaveformState, waveform};

fn setup() -> (Synth, Pyramid) {
    let src = Synth {
        rate: 48_000,
        frames: 48_000 * 20,
    };
    let py = Pyramid::new(src.frames, 2);
    build_progressively(&py, &src, 48_000);
    (src, py)
}

#[test]
fn drag_creates_loop_and_snapshot_matches() {
    let (src, py) = setup();
    let mut st = WaveformState::new(src.rate, src.frames);
    st.playhead = 5.0;
    let mut harness = Harness::builder()
        .with_size(egui::vec2(800.0, 240.0))
        .wgpu()
        .build_ui_state(
            |ui, st: &mut WaveformState| {
                egui::CentralPanel::default().show(ui, |ui| {
                    ui.label("waveform");
                    waveform(ui, st, &py, &src, 200.0);
                });
            },
            st,
        );
    harness.run();
    let _ = harness.get_by_label("waveform");

    // Drag from x=200 to x=400 on the waveform (784 px wide after the 8 px panel margin,
    // 20 s long): loop from (200-8)/784*20 = 4.9 s to (400-8)/784*20 = 10.0 s.
    harness.drag_at(egui::pos2(200.0, 120.0));
    harness.run();
    harness.hover_at(egui::pos2(300.0, 120.0));
    harness.run();
    harness.hover_at(egui::pos2(400.0, 120.0));
    harness.run();
    harness.drop_at(egui::pos2(400.0, 120.0));
    harness.run();
    let (a, b) = harness.state().loop_ab.expect("loop created");
    assert!(
        (a - 4.9).abs() < 0.15 && (b - 10.0).abs() < 0.15,
        "loop {a}..{b}"
    );

    harness.snapshot("waveform_loop");
}
