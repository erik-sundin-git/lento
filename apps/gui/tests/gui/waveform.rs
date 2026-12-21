// SPDX-License-Identifier: GPL-3.0-or-later
//! Waveform drawing: snapshots (software Vulkan: `VK_DRIVER_FILES=$LAVAPIPE_ICD`) and the
//! frame-time check against the ADR 0004 budget.

use std::sync::Arc;
use std::time::Instant;

use egui_kittest::Harness;
use lento_engine::{Engine, EngineConfig, PeakPyramid};
use lento_gui::App;
use lento_gui::theme::{Theme, ThemeChoice};
use lento_gui::waveform::WaveView;

const RATE: u32 = 44_100;

/// A mono signal with a slow swell, so the bars change along the song.
fn pyramid(secs: u32) -> Arc<PeakPyramid> {
    let frames = u64::from(secs) * u64::from(RATE);
    let pcm: Vec<f32> = (0..frames)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            (t * 220.0 * std::f32::consts::TAU).sin()
                * (0.25 + 0.7 * (t * std::f32::consts::TAU / 6.0).sin().abs())
        })
        .collect();
    let py = PeakPyramid::new(1, frames);
    assert_eq!(py.fill(0, &pcm), frames);
    Arc::new(py)
}

/// Renders the shell with a 30 s song; `setup` runs after the first frame so that the
/// viewport knows its width.
fn scene(choice: ThemeChoice, setup: impl FnOnce(&mut WaveView)) -> Harness<'static, App> {
    let (engine, rx) = Engine::new(EngineConfig::default()).expect("null engine");
    let mut app = App::new(&egui::Context::default(), engine, rx, None, None);
    app.set_theme(choice);
    app.wave_mut().set_song(pyramid(30), RATE);
    let mut h = Harness::builder()
        .with_size(egui::vec2(800.0, 480.0))
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run();
    setup(h.state_mut().wave_mut());
    h.run();
    h
}

fn zoomed(w: &mut WaveView) {
    w.viewport.zoom_at(0.0, 0.2);
    w.playhead = 9.0;
}

fn with_loop(w: &mut WaveView) {
    zoomed(w);
    w.loop_ab = Some((7.5, 12.0));
    w.pre_roll = 1.0;
    w.grid = (0..40).map(|i| 5.0 + f64::from(i) * 0.5).collect();
}

#[test]
fn snapshot_full_song() {
    scene(ThemeChoice::Dark, |w| w.playhead = 4.0).snapshot("wave_full_dark");
}

#[test]
fn snapshot_zoomed() {
    scene(ThemeChoice::Dark, zoomed).snapshot("wave_zoomed_dark");
}

#[test]
fn snapshot_loop_dark() {
    scene(ThemeChoice::Dark, with_loop).snapshot("wave_loop_dark");
}

#[test]
fn snapshot_loop_light() {
    scene(ThemeChoice::Light, with_loop).snapshot("wave_loop_light");
}

#[test]
fn snapshot_loop_high_contrast() {
    scene(ThemeChoice::HighContrast, with_loop).snapshot("wave_loop_high_contrast");
}

#[test]
fn follow_places_playhead_at_one_third_when_zoomed() {
    let mut h = scene(ThemeChoice::Dark, |w| {
        w.viewport.zoom_at(0.0, 0.2);
        w.playhead = 15.0;
    });
    let vp = h.state_mut().wave_mut().viewport;
    let x = vp.x_at(15.0);
    assert!((x - vp.width() / 3.0).abs() < 1.0, "playhead at {x}");
}

/// ADR 0004: columns plus mesh for 1920 px cost well under 1 ms in release. The debug bound
/// is loose (25 ms mean) because unoptimised code is 10 to 30 times slower; it still
/// catches an accidental per-frame allocation storm or a quadratic loop.
#[test]
fn frame_time_for_1920_columns_and_mesh() {
    let mut w = WaveView::default();
    w.set_song(pyramid(60), RATE);
    w.viewport.set_width(1920.0);
    let rect = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1920.0, 300.0));
    let color = Theme::Dark.tokens().text_dim;
    for secs_per_px in [0.03, 0.005, 0.001] {
        w.viewport
            .zoom_at(0.0, secs_per_px / w.viewport.secs_per_px());
        let mesh = w.detail_mesh(rect, 1.0, color);
        assert_eq!(mesh.vertices.len(), 4 * 1920);
        let t0 = Instant::now();
        let n = 100;
        for _ in 0..n {
            std::hint::black_box(w.detail_mesh(rect, 1.0, color));
        }
        let mean_ms = t0.elapsed().as_secs_f64() * 1e3 / f64::from(n);
        assert!(
            mean_ms < 25.0,
            "{secs_per_px} s/px: {mean_ms:.2} ms per frame"
        );
    }
}

#[test]
fn an_inactive_loop_is_drawn_dim() {
    let t = Theme::Dark.tokens();
    let mut w = WaveView::default();
    w.looping = true;
    assert_eq!(w.loop_color(&t), t.accent);
    w.looping = false;
    assert_eq!(w.loop_color(&t), t.text_dim);
}
