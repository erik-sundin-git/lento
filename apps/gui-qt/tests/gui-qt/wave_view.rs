// SPDX-License-Identifier: GPL-3.0-or-later
//! Q3: the waveform in the running app, through the test root `qml/wave/WaveRoot.qml`: a
//! snapshot of a generated song with a loop (xcb only), and the spike S3 zoom run as a
//! frame-time smoke (reports p99; asserts only a loose bound so CI is not flaky).

use std::path::{Path, PathBuf};

use crate::harness::{run_app, text};
use crate::snapshot::assert_snapshot;

/// A mono 8 kHz WAV of `secs` s: a 220 Hz sine under a slow envelope, so the bars vary.
fn song(dir: &Path, secs: u32) -> PathBuf {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 8000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let p = dir.join("wave.wav");
    let mut w = hound::WavWriter::create(&p, spec).expect("create wav");
    for i in 0..8000 * secs {
        let t = f64::from(i) / 8000.0;
        let env = 0.15 + 0.75 * (std::f64::consts::PI * t / 6.0).sin().abs();
        let v = env * (std::f64::consts::TAU * 220.0 * t).sin();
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

fn root_url() -> String {
    format!(
        "file://{}/tests/gui-qt/qml/wave/WaveRoot.qml",
        env!("CARGO_MANIFEST_DIR")
    )
}

#[test]
fn waveform_with_a_loop_matches_golden() {
    let dir = temp_dir("wave-shot");
    let path = song(&dir, 12);
    let url = root_url();
    assert_snapshot(
        "waveform_loop",
        &["--qml", &url, "--song", path.to_str().expect("utf-8")],
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// The p99 frame interval of the zoom run must stay below this (ms). Loose on purpose: CI
/// machines are shared and software-rendered; the spike bar (17.7 ms) is checked by hand.
const P99_LIMIT_MS: f64 = 250.0;

#[test]
fn zoom_run_frame_times_stay_within_a_loose_bound() {
    let dir = temp_dir("wave-zoom");
    let path = song(&dir, 600);
    let url = root_url();
    let out = run_app(&[
        "--qml",
        &url,
        "--song",
        path.to_str().expect("utf-8"),
        "--zoom-run",
        "8",
    ]);
    let log = text(&out);
    let _ = std::fs::remove_dir_all(dir);
    assert_eq!(out.status.code(), Some(0), "zoom run failed:\n{log}");
    let line = log
        .lines()
        .find_map(|l| l.split_once("zoom-run: ").map(|(_, r)| r.to_owned()))
        .unwrap_or_else(|| panic!("no zoom-run line:\n{log}"));
    eprintln!("zoom-run: {line}");
    let field = |name: &str| -> f64 {
        let mut it = line.split_whitespace();
        it.position(|w| w == name)
            .and_then(|_| it.next())
            .and_then(|v| v.parse().ok())
            .unwrap_or_else(|| panic!("no {name} in {line}"))
    };
    assert!(field("frames") >= 60.0, "too few frames: {line}");
    assert!(field("p99_ms") < P99_LIMIT_MS, "p99 frame interval: {line}");
}
