// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used, clippy::field_reassign_with_default)]
//! The trainer in the practice row (M3-15b; SPEC-TRAIN-001 AC7, SPEC-GUI-001 AC1).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use slowdown_engine::{Engine, EngineConfig};
use slowdown_gui::App;
use slowdown_session::{Session, Store};

fn wav(dir: &Path, name: &str, secs: u32) -> PathBuf {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 8000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let p = dir.join(name);
    let mut w = hound::WavWriter::create(&p, spec).unwrap();
    for i in 0..8000 * secs {
        w.write_sample(((i % 80) as i16 - 40) * 100).unwrap();
    }
    w.finalize().unwrap();
    p
}

fn until(h: &mut Harness<'static, App>, what: &str, f: impl Fn(&App) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !f(h.state()) {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn open(sessions: &Path, song: &Path) -> Harness<'static, App> {
    let (engine, rx) = Engine::new(EngineConfig::default()).unwrap();
    let mut app = App::new(&egui::Context::default(), engine, rx, None, None);
    app.set_session_dir(Some(sessions.to_path_buf()));
    let h = Harness::builder()
        .with_size(egui::vec2(1280.0, 720.0))
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.state().open_file(song.to_path_buf());
    h
}

/// A 20 s song with a loop 2-6 s and trainer settings 60 to 100 %, +5 every 2 passes.
fn scene(with_loop: bool) -> (tempfile::TempDir, Harness<'static, App>) {
    let d = tempfile::tempdir().unwrap();
    let sessions = d.path().join("s");
    let song = wav(d.path(), "a.wav", 20);
    let key = slowdown_session::fast_id(&song).unwrap();
    let mut s = Session::default();
    if with_loop {
        s.temp_loop = Some(slowdown_session::Loop {
            id: "temp".into(),
            a: 2.0,
            b: 6.0,
            enabled: true,
            ..Default::default()
        });
    }
    s.trainer.start_speed = 0.6;
    s.trainer.end_speed = 1.0;
    s.trainer.step = 5.0;
    s.trainer.repeats = 2;
    Store::new(sessions.clone())
        .save_for(&song, &key, &s)
        .unwrap();
    let mut h = open(&sessions, &song);
    until(&mut h, "the restore", |a| a.view().duration > 0.0);
    h.step();
    (d, h)
}

#[test]
fn the_summary_shows_the_restored_settings() {
    let (_d, h) = scene(true);
    let _ = h.get_by_label("60 -> 100 %, +5 every 2");
}

#[test]
fn start_runs_the_trainer_and_a_manual_speed_change_stops_it() {
    let (_d, mut h) = scene(true);
    h.get_by_label("Trainer").click();
    until(&mut h, "the trainer running", |a| a.view().aux.pr.running());
    until(&mut h, "its first progress", |a| {
        a.view()
            .aux
            .pr
            .progress
            .is_some_and(|p| p.running && p.passes < 2)
    });
    h.step();
    let _ = h.get_by_label("60 -> 100 %, +5 every 2, pass 1");
    // SPEC-TRAIN-001 AC7: a manual speed change ends the run.
    h.get_by_label("Speed up").click();
    until(&mut h, "the trainer stopped", |a| {
        !a.view().aux.pr.running()
    });
    h.step();
    let _ = h.get_by_label("60 -> 100 %, +5 every 2");
    // The toggle stops it too.
    h.get_by_label("Trainer").click();
    until(&mut h, "running again", |a| a.view().aux.pr.running());
    h.get_by_label("Trainer").click();
    until(&mut h, "stopped again", |a| !a.view().aux.pr.running());
}

#[test]
fn the_trainer_needs_a_loop() {
    let (_d, h) = scene(false);
    assert!(h.get_by_label("Trainer").accesskit_node().is_disabled());
}

#[test]
fn the_popover_edits_the_settings() {
    let (_d, mut h) = scene(true);
    h.get_by_label("Trainer settings").click();
    for _ in 0..4 {
        h.step();
    }
    for l in ["Start", "Target", "Step", "Every"] {
        let _ = h.get_by_label(l);
    }
    // Drag-values: a key-driven change through the model is the same path as the widget's.
    let pr = &mut h.state_mut().view_mut().aux.pr;
    pr.trainer.every = 3;
    h.step();
    let _ = h.get_by_label("60 -> 100 %, +5 every 3");
}

#[test]
fn settings_survive_a_reopen() {
    let (d, mut h) = scene(true);
    h.state_mut().view_mut().aux.pr.trainer.step = 2.5;
    h.state_mut().view_mut().aux.dirty = true;
    h.step();
    drop(h); // `Files` saves on drop
    let song = d.path().join("a.wav");
    let mut h = open(&d.path().join("s"), &song);
    until(&mut h, "the restore", |a| a.view().duration > 0.0);
    h.step();
    let _ = h.get_by_label("60 -> 100 %, +2.5 every 2");
}
