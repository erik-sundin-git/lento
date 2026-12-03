// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)]
//! The Trainer tab (M4-17; SPEC-TRAIN-001 AC5/AC8, SPEC-TRAIN-002 AC1-AC4, SPEC-GUI-014).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui::Modifiers;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use lento_control::{Shell, Tab};
use lento_engine::{Engine, EngineConfig, TrainerSettings};
use lento_gui::App;
use lento_session::{Session, Store};
use lento_types::Speed;

fn wav(dir: &Path, secs: u32) -> PathBuf {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 8000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let p = dir.join("a.wav");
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

fn shell() -> Shell {
    Shell {
        sidebar: false,
        drawer: true,
        tab: Tab::Trainer,
        trainer_strip: true,
    }
}

/// A 20 s song, a saved loop "Riff" (2-4 s) and trainer settings 60 to 70 %, +5 every
/// `every` passes. The window is tall: the drawer sits above the bottom panels.
fn scene(every: u32) -> (tempfile::TempDir, Harness<'static, App>) {
    let d = tempfile::tempdir().unwrap();
    let sessions = d.path().join("s");
    let song = wav(d.path(), 20);
    let key = lento_session::fast_id(&song).unwrap();
    let mut s = Session::default();
    s.trainer.start_speed = 0.6;
    s.trainer.end_speed = 0.7;
    s.trainer.step = 5.0;
    s.trainer.repeats = every;
    let id = s.save_loop(2.0, 4.0, 20.0, Some("Riff"), None, false);
    s.active_loop = Some(id);
    s.loops[0].trainer_reached = Some(0.85);
    s.loops[0].personal_best = Some(0.9);
    s.temp_loop = Some(lento_session::Loop {
        id: "temp".into(),
        a: 2.0,
        b: 4.0,
        enabled: true,
        ..Default::default()
    });
    Store::new(sessions.clone())
        .save_for(&song, &key, &s)
        .unwrap();
    let (engine, rx) = Engine::new(EngineConfig::default()).unwrap();
    let mut app = App::new(&egui::Context::default(), engine, rx, None, None);
    app.set_session_dir(Some(sessions));
    app.set_shell(shell());
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 1300.0))
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.state().open_file(song);
    until(&mut h, "the restore", |a| a.files().ready());
    h.step();
    (d, h)
}

#[test]
fn the_worked_example_runs_through_the_panel() {
    // SPEC-TRAIN-001 AC8: 60 to 70, step 5, every 2.
    let t = TrainerSettings::new(
        Speed::from_percent(60.0).value,
        Speed::from_percent(70.0).value,
        5.0,
        2,
    );
    let got: Vec<f64> = (0..6).map(|p| t.speed_after(p).percent()).collect();
    assert_eq!(got, [60.0, 60.0, 65.0, 65.0, 70.0, 70.0]);
    let (_d, mut h) = scene(2);
    h.get_by_label("Start trainer").click();
    until(&mut h, "the trainer running", |a| {
        a.view().aux.pr.progress.is_some_and(|p| {
            p.running && p.settings.every == 2 && (p.speed.percent() - 60.0).abs() < 0.05
        })
    });
    h.step();
    let _ = h.get_by_label("Stop trainer");
    h.get_by_label("Stop trainer").click();
    until(&mut h, "stopped", |a| !a.view().aux.pr.running());
}

#[test]
fn the_manual_gate_holds_the_speed_until_confirmed() {
    let (_d, mut h) = scene(1);
    h.get_by_label("Manual gate").click();
    h.step();
    h.get_by_label("Start trainer").click();
    until(&mut h, "the gate at the start speed", |a| {
        (a.view().speed.percent() - 60.0).abs() < 0.05
    });
    // The null engine plays no audio in tests, so no wrap arrives: the stepping itself is
    // tested on `control::TrainerDriver::on_wrap`. Here: the gate holds 60 % and shows it,
    // and Ctrl+Enter confirms.
    assert!((h.state().view().speed.percent() - 60.0).abs() < 0.05);
    let _ = h.get_by_label("Gate at 60.0 %: confirm a clean pass to step up");
    h.key_press_modifiers(Modifiers::COMMAND, egui::Key::Enter);
    h.step();
    assert_eq!(h.state().view().msg, "clean pass");
    assert!(
        (h.state().view().speed.percent() - 60.0).abs() < 0.05,
        "held until a wrap"
    );
}

#[test]
fn best_is_shown_and_the_chime_is_a_stored_setting() {
    let (_d, mut h) = scene(2);
    let _ = h.get_by_label("Riff: reached 85 %, best 90 %");
    let on = |h: &Harness<'static, App>| {
        h.state()
            .view()
            .session
            .trainer
            .extra
            .get("chime")
            .map(|v| v.to_string())
    };
    // Default on; the checkbox turns it off and the session keeps it.
    h.get_by_label("Chime at target").click();
    h.step();
    h.step();
    assert_eq!(on(&h).as_deref(), Some("false"));
    h.get_by_label("Ramp again").click();
    h.step();
    h.step();
    let at = h.state().view().session.trainer.extra.get("at_target");
    assert_eq!(at.map(|v| v.to_string()).as_deref(), Some("\"again\""));
}
