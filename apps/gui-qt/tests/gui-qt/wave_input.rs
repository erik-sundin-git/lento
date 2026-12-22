// SPDX-License-Identifier: GPL-3.0-or-later
//! Q4: pointer gestures on the waveform: the presenter mapping (pixel to time at a zoom and a
//! device pixel ratio, grab areas, click, drag, wheel), and the QML input on a real song
//! (`qml/input/tst_wave_input.qml`: drag creates a loop, flag drag keeps looping on or off,
//! double-click toggles). The snapshot with flags, tabs and the overview is `waveform_loop`
//! (`wave_view.rs`).

use std::path::{Path, PathBuf};

use lento_gui_qt::wave::{Feed, Wave};
use lento_gui_qt::wave_input::Out;

use crate::harness::{run_app, text};
use crate::qmltest::parse_failures;

/// A 60 s song at 600 logical px: 0.1 s per px, loop 10-20 s (x 100-200) when `looped`.
fn wave(looped: bool) -> Wave {
    let mut w = Wave::new();
    w.viewport_mut().set_width(600.0);
    w.follow(Feed {
        duration: 60.0,
        loop_ab: looped.then_some((10.0, 20.0)),
        ..Feed::default()
    });
    w
}

#[test]
fn pixel_maps_to_time_and_keeps_its_time_when_zooming_or_changing_dpr() {
    let mut w = wave(false);
    let vp = *w.viewport();
    assert!((vp.time_at(300.0) - 30.0).abs() < 1e-9);
    w.viewport_mut().zoom_at(300.0, 0.5);
    let z = *w.viewport();
    assert!((z.secs_per_px() - 0.05).abs() < 1e-9);
    assert!(
        (z.time_at(300.0) - 30.0).abs() < 1e-9,
        "zoom keeps the pointer's time"
    );
    // Input is in logical px: the columns of a 2x display double, the mapping does not.
    let (_, c1) = w.columns(1.0, 4096);
    let n1 = c1.len();
    let (_, c2) = w.columns(2.0, 4096);
    assert_eq!(c2.len(), n1 * 2);
    assert!((w.viewport().time_at(300.0) - 30.0).abs() < 1e-9);
}

#[test]
fn click_seeks_and_a_jitter_under_three_px_is_still_a_click() {
    let mut w = wave(false);
    w.press(250.0, 100.0, false);
    assert_eq!(w.drag(252.0), Out::None);
    assert_eq!(w.release(252.0, false), Out::Seek(25.0));
}

#[test]
fn three_px_is_a_drag() {
    let mut w = wave(false);
    w.press(250.0, 100.0, false);
    assert!(matches!(w.drag(253.0), Out::Preview { .. }));
    assert!(matches!(w.release(253.0, false), Out::NewLoop { .. }));
}

#[test]
fn drag_makes_a_loop_either_way_with_a_live_preview() {
    let mut w = wave(false);
    w.press(250.0, 100.0, false);
    assert_eq!(w.drag(150.0), Out::Preview { a: 15.0, b: 25.0 });
    assert_eq!(
        w.release(100.0, true),
        Out::NewLoop {
            from: 25.0,
            to: 10.0,
            free: true
        }
    );
}

#[test]
fn drag_past_the_ends_clamps_to_the_song() {
    let mut w = wave(false);
    w.press(300.0, 100.0, false);
    assert_eq!(w.drag(900.0), Out::Preview { a: 30.0, b: 60.0 });
}

#[test]
fn flags_have_a_wide_grab_area_line_band_and_tab() {
    let w = wave(true);
    // The line of A is at x 100, B at 200.
    assert_eq!(w.flag_at(100.0, 100.0), Some(true));
    assert_eq!(
        w.flag_at(107.0, 100.0),
        Some(true),
        "8 px band on each side"
    );
    assert_eq!(w.flag_at(193.0, 100.0), Some(false));
    assert_eq!(w.flag_at(150.0, 100.0), None);
    assert_eq!(
        w.flag_at(120.0, 100.0),
        None,
        "outside the band, below the tab"
    );
    assert_eq!(w.flag_at(120.0, 10.0), Some(true), "A's tab hangs right");
    assert_eq!(w.flag_at(180.0, 10.0), Some(false), "B's tab hangs left");
    assert_eq!(w.flag_at(120.0, 40.0), None);
}

#[test]
fn flag_drag_previews_from_the_press_time_loop_and_commits_on_release() {
    let mut w = wave(true); // loop 10-20 s
    w.press(103.0, 100.0, false);
    // Moves never compound: each preview starts from (10, 20), B stays the other edge.
    assert_eq!(w.drag(130.0), Out::Preview { a: 13.0, b: 20.0 });
    assert_eq!(w.drag(150.0), Out::Preview { a: 15.0, b: 20.0 });
    // Past the other flag: the edges swap, the loop does not collapse.
    assert_eq!(w.drag(250.0), Out::Preview { a: 20.0, b: 25.0 });
    assert_eq!(w.drag(260.0), Out::Preview { a: 20.0, b: 26.0 });
    assert_eq!(
        w.release(260.0, false),
        Out::Flag {
            is_a: true,
            t: 26.0,
            free: false
        }
    );
    // A press and release on a flag without moving does nothing (no seek).
    w.press(200.0, 100.0, false);
    assert_eq!(w.release(200.0, false), Out::None);
}

#[test]
fn a_cancelled_gesture_sends_nothing() {
    let mut w = wave(true);
    w.press(103.0, 100.0, false);
    assert!(matches!(w.drag(130.0), Out::Preview { .. }));
    w.cancel();
    assert_eq!(w.release(130.0, false), Out::None);
}

#[test]
fn shift_drag_extends_the_loop() {
    let mut w = wave(true);
    w.press(300.0, 100.0, true);
    assert_eq!(w.drag(400.0), Out::Preview { a: 10.0, b: 40.0 });
    assert_eq!(
        w.release(400.0, false),
        Out::Extend {
            to: 40.0,
            free: false
        }
    );
}

#[test]
fn double_click_toggles_only_for_a_plain_unmoved_press_inside_the_loop() {
    let mut w = wave(true);
    w.press(150.0, 100.0, false);
    assert_eq!(w.double_click(150.0), Out::ToggleLoop);
    w.press(300.0, 100.0, false);
    assert_eq!(w.double_click(300.0), Out::None, "outside the loop");
    w.press(101.0, 100.0, false);
    assert_eq!(w.double_click(101.0), Out::None, "on a flag line");
    w.press(150.0, 100.0, true);
    assert_eq!(w.double_click(150.0), Out::None, "Shift");
    w.press(150.0, 100.0, false);
    let _ = w.drag(170.0);
    assert_eq!(w.double_click(170.0), Out::None, "moved");
    let mut n = wave(false);
    n.press(150.0, 100.0, false);
    assert_eq!(n.double_click(150.0), Out::None, "no loop");
}

#[test]
fn wheel_scrolls_and_ctrl_wheel_zooms_around_the_pointer() {
    let mut w = wave(false);
    let t = w.viewport().time_at(300.0);
    w.wheel(300.0, 0.0, 120.0, true);
    assert!(w.viewport().secs_per_px() < 0.1, "ctrl + wheel up zooms in");
    assert!((w.viewport().time_at(300.0) - t).abs() < 1e-6);
    let spp = w.viewport().secs_per_px();
    let s = w.viewport().start();
    w.wheel(300.0, 0.0, -120.0, false);
    assert!(w.viewport().start() > s, "wheel down scrolls later");
    assert_eq!(w.viewport().secs_per_px(), spp, "no zoom without Ctrl");
    let s = w.viewport().start();
    w.wheel(300.0, 120.0, 0.0, false);
    assert!(
        w.viewport().start() < s,
        "horizontal wheel left scrolls earlier"
    );
}

#[test]
fn center_on_puts_the_time_in_the_middle() {
    let mut w = wave(false);
    w.viewport_mut().zoom_at(300.0, 0.25);
    w.center_on(40.0);
    let vp = *w.viewport();
    assert!((vp.start() + vp.span() / 2.0 - 40.0).abs() < 1e-6);
}

/// A mono 8 kHz WAV of `secs` s.
fn song(dir: &Path, secs: u32) -> PathBuf {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 8000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let p = dir.join("song.wav");
    let mut w = hound::WavWriter::create(&p, spec).expect("create wav");
    for i in 0..8000 * secs {
        let t = f64::from(i) / 8000.0;
        let v = 0.6 * (std::f64::consts::TAU * 220.0 * t).sin();
        w.write_sample((v * 30000.0) as i16).expect("write sample");
    }
    w.finalize().expect("finish wav");
    p
}

fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("lento-gui-qt-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("temp dir");
    d
}

/// The QML input test runs in a temp dir next to a generated `song.wav`.
#[test]
fn qml_mouse_events_drive_the_loop() {
    let dir = temp_dir("wave-input-qml");
    song(&dir, 12);
    let src = format!(
        "{}/tests/gui-qt/qml/input/tst_wave_input.qml",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::copy(src, dir.join("tst_wave_input.qml")).expect("copy qml test");
    let out = run_app(&["--qmltest", dir.to_str().expect("utf-8")]);
    let log = text(&out);
    let failures = parse_failures(&log);
    assert!(
        out.status.code() == Some(0) && failures.is_empty() && log.contains("Totals:"),
        "exit {:?}, failures {failures:#?}\n{log}",
        out.status.code()
    );
    let _ = std::fs::remove_dir_all(dir);
}
