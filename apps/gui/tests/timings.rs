// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)]
//! M3-12: the "Snappy" exit-criterion measurements (M3.md). Ignored by default; run on the vps with
//! `cargo test --release -p lento-gui --test timings -- --ignored --nocapture` and read the
//! `TIMING` lines. Headless: null audio backend, software (lavapipe) renderer, kittest frames.
//! A frame here is `Harness::step` (layout and widgets, no GPU submit), so the numbers are the CPU
//! cost of the UI; real window, real GPU and real sound card need the owner's machine.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use lento_engine::{Engine, EngineConfig, PlayState};
use lento_gui::App;

fn wav(dir: &Path, name: &str, secs: u32) -> PathBuf {
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 44_100,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let p = dir.join(name);
    let mut w = hound::WavWriter::create(&p, spec).unwrap();
    for i in 0..44_100 * secs {
        let s = (((i % 100) as i16) - 50) * 200;
        w.write_sample(s).unwrap();
        w.write_sample(s).unwrap();
    }
    w.finalize().unwrap();
    p
}

fn build(sessions: &Path, size: egui::Vec2) -> Harness<'static, App> {
    let (engine, rx) = Engine::new(EngineConfig::default()).expect("null engine");
    let mut app = App::new(&egui::Context::default(), engine, rx, None, None);
    app.set_session_dir(Some(sessions.to_path_buf()));
    Harness::builder()
        .with_size(size)
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.show(ui), app)
}

#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

fn p99(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    v[(v.len() * 99 / 100).min(v.len() - 1)]
}

#[test]
#[ignore = "timing measurement: run on the vps with --release --nocapture"]
fn snappy_timings() {
    let d = tempfile::tempdir().unwrap();
    let sessions = d.path().join("s");
    let song = wav(d.path(), "five.wav", 300);

    // Cold start: engine, app and the first frame (includes creating the renderer).
    let t0 = Instant::now();
    let mut h = build(&sessions, egui::vec2(1920.0, 1080.0));
    h.step();
    println!("TIMING cold_start_first_frame_ms {:.0}", ms(t0));

    // Drop to sound: from the drop event to `Playing`, stepping frames like the app does.
    let t0 = Instant::now();
    let f: egui::DroppedFileHandle = std::sync::Arc::new(Dropped(song));
    h.input_mut().dropped_files.push(f);
    while h.state().play_state() != PlayState::Playing {
        assert!(t0.elapsed() < Duration::from_secs(20), "never played");
        h.step();
        std::thread::sleep(Duration::from_millis(1));
    }
    println!("TIMING drop_to_playing_ms {:.0}", ms(t0));

    // Key to changed frame: the view shows the new speed after the one frame that sees the key.
    let (mut worst_frames, mut key_ms) = (0, Vec::new());
    for i in 0..100 {
        let before = h.state().view().speed.percent();
        let t = Instant::now();
        h.key_press(if i % 2 == 0 {
            egui::Key::Equals
        } else {
            egui::Key::Minus
        });
        let mut frames = 0;
        while h.state().view().speed.percent() == before && frames < 5 {
            h.step();
            frames += 1;
        }
        worst_frames = worst_frames.max(frames);
        key_ms.push(ms(t));
    }
    println!(
        "TIMING key_to_frame_worst_frames {worst_frames} p99_ms {:.2}",
        p99(&mut key_ms)
    );

    // Frame time while playing at 1920 px.
    let mut frame_ms = Vec::new();
    for _ in 0..600 {
        let t = Instant::now();
        h.step();
        frame_ms.push(ms(t));
        std::thread::sleep(Duration::from_millis(2));
    }
    let mean = frame_ms.iter().sum::<f64>() / frame_ms.len() as f64;
    println!(
        "TIMING frame_ms_1920_playing mean {mean:.2} p99 {:.2} max {:.2}",
        p99(&mut frame_ms.clone()),
        frame_ms.iter().cloned().fold(0.0, f64::max)
    );

    // M4-23: the same with the drawer open on the EQ tab (M4 criterion: p99 < 4 ms).
    h.state_mut().set_shell(lento_control::Shell {
        sidebar: false,
        drawer: true,
        tab: lento_control::Tab::Eq,
        trainer_strip: true,
    });
    h.step();
    let mut drawer_ms = Vec::new();
    for _ in 0..600 {
        let t = Instant::now();
        h.step();
        drawer_ms.push(ms(t));
        std::thread::sleep(Duration::from_millis(2));
    }
    let mean = drawer_ms.iter().sum::<f64>() / drawer_ms.len() as f64;
    println!(
        "TIMING frame_ms_1920_drawer_open mean {mean:.2} p99 {:.2} max {:.2}",
        p99(&mut drawer_ms.clone()),
        drawer_ms.iter().cloned().fold(0.0, f64::max)
    );
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1e3
}
