// SPDX-License-Identifier: GPL-3.0-or-later
//! Transport deck, readout and status line (M3-08a): kittest, headless.

use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use slowdown_engine::{Engine, EngineConfig, PlayState};
use slowdown_gui::App;
use slowdown_gui::theme::MIN_CONTROL;

/// A 10 s mono 8 kHz silent WAV.
fn silent_wav(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("slowdown-gui-m308-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp file");
    let path = dir.join(name);
    let data = vec![0u8; 8000 * 2 * 10];
    let mut w = Vec::new();
    w.extend_from_slice(b"RIFF");
    w.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    w.extend_from_slice(b"WAVEfmt ");
    w.extend_from_slice(&16u32.to_le_bytes());
    w.extend_from_slice(&1u16.to_le_bytes()); // PCM
    w.extend_from_slice(&1u16.to_le_bytes()); // mono
    w.extend_from_slice(&8000u32.to_le_bytes());
    w.extend_from_slice(&16000u32.to_le_bytes());
    w.extend_from_slice(&2u16.to_le_bytes());
    w.extend_from_slice(&16u16.to_le_bytes());
    w.extend_from_slice(b"data");
    w.extend_from_slice(&(data.len() as u32).to_le_bytes());
    w.extend_from_slice(&data);
    std::fs::write(&path, w).expect("temp file");
    path
}

fn harness(file: Option<std::path::PathBuf>) -> Harness<'static, App> {
    let (engine, rx) = Engine::new(EngineConfig::default()).expect("null engine");
    let ctx = egui::Context::default();
    let app = App::new(&ctx, engine, rx, Some("No audio device".into()), file);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 720.0))
        .wgpu()
        .build_ui_state(
            |ui, app: &mut App| {
                app.show(ui);
            },
            app,
        );
    h.step(); // not `run`: a song opened here starts playing and repaints continuously
    h
}

/// A loaded song, paused at 0. Opening a song starts it (S1), so this pauses and rewinds.
fn loaded() -> Harness<'static, App> {
    let mut h = harness(Some(silent_wav("a.wav")));
    wait_for(&mut h, "song loaded", |a| a.title().is_some());
    wait_for(&mut h, "auto-play", |a| {
        a.play_state() == PlayState::Playing
    });
    h.step();
    h.get_by_label("Pause").click();
    wait_for(&mut h, "paused", |a| a.play_state() == PlayState::Paused);
    h.get_by_label("Go to start").click();
    wait_for(&mut h, "at 0", |a| a.view().pos < 0.001);
    h.run();
    h
}

fn wait_for(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t0 = Instant::now();
    while !ok(h.state()) {
        assert!(t0.elapsed() < Duration::from_secs(20), "timed out: {what}");
        std::thread::sleep(Duration::from_millis(10));
        h.step(); // run() would panic while playing: the app repaints continuously
    }
}

#[test]
fn deck_has_all_controls_at_44px() {
    let h = harness(None);
    for l in [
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
        let r = h.get_by_label(l).rect();
        assert!(
            r.width() >= MIN_CONTROL && r.height() >= MIN_CONTROL,
            "{l} is {}x{}",
            r.width(),
            r.height()
        );
    }
    let _ = h.get_by_label("0:00.000 / 0:00.000");
}

#[test]
fn status_line_shows_all_fields() {
    let h = harness(None);
    let _ = h.get_by_label("no audio device | -- Hz | latency -- | quality best | CPU --");
}

#[test]
fn play_pause_and_readout_follow_the_engine() {
    let mut h = loaded();
    let _ = h.get_by_label("0:00.000 / 0:10.000");
    h.get_by_label("Play").click();
    wait_for(&mut h, "playing", |a| a.play_state() == PlayState::Playing);
    h.step();
    let _ = h.get_by_label("Pause");
    h.get_by_label("Pause").click();
    wait_for(&mut h, "paused", |a| a.play_state() == PlayState::Paused);
}

#[test]
fn seek_buttons_move_the_readout() {
    let mut h = loaded();
    h.get_by_label("Forward 2 s").click();
    wait_for(&mut h, "readout 0:02", |a| {
        (a.view().pos - 2.0).abs() < 0.05
    });
    h.get_by_label("Go to end").click();
    wait_for(&mut h, "end", |a| a.view().pos > 9.9);
    h.get_by_label("Go to start").click();
    wait_for(&mut h, "start", |a| a.view().pos < 0.05);
    let _ = h.get_by_label("0:00.000 / 0:10.000");
}

#[test]
fn loop_without_a_region_is_refused_with_a_message() {
    let mut h = loaded();
    h.get_by_label("Loop").click();
    h.run();
    assert_eq!(h.state().view().msg, "no loop: set A and B first");
}

/// SPEC-GUI-010 AC7: the A and B buttons set the loop at the playhead, like `[` and `]`.
#[test]
fn a_and_b_buttons_set_the_loop_at_the_playhead() {
    let mut h = loaded();
    h.get_by_label("Forward 2 s").click();
    wait_for(&mut h, "at 2 s", |a| (a.view().pos - 2.0).abs() < 0.05);
    h.get_by_label("Set A").click();
    h.get_by_label("Forward 2 s").click();
    wait_for(&mut h, "at 4 s", |a| (a.view().pos - 4.0).abs() < 0.05);
    h.get_by_label("Set B").click();
    wait_for(&mut h, "loop 2-4 s", |a| {
        a.view()
            .region
            .is_some_and(|r| (r.a().secs() - 2.0).abs() < 0.05 && (r.b().secs() - 4.0).abs() < 0.05)
    });
}
