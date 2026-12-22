// SPDX-License-Identifier: GPL-3.0-or-later
//! Q9: the trainer and EQ & Mix page presenters on a real engine (null audio backend), the
//! QObjects without QML, and one snapshot of each page.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use lento_audio_out::{NullOutput, SystemClock};
use lento_engine::{AudioPlayback, Engine, EngineConfig, Event};
use lento_gui_qt::mix::{self, qobject as mix_q};
use lento_gui_qt::player::{Player, Setup};
use lento_gui_qt::trainer::{self, qobject as trainer_q};
use lento_gui_qt::worker::Done;

use crate::snapshot::assert_snapshot;

fn rig() -> (Player, Receiver<Done>) {
    let clock = Arc::new(SystemClock::default());
    let pb = AudioPlayback::new(NullOutput::new(clock)).expect("null playback");
    let (engine, events) = Engine::with_playback(EngineConfig::default(), pb).expect("engine");
    let (tx, rx) = mpsc::channel();
    let p = Player::new(engine, events, Setup::default(), move |d| {
        let _ = tx.send(d);
    });
    (p, rx)
}

fn player() -> Player {
    rig().0
}

fn song(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("lento-gui-qt-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 8000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let p = dir.join("song.wav");
    let mut w = hound::WavWriter::create(&p, spec).expect("create wav");
    for i in 0..8000 * 6 {
        w.write_sample(((i % 80) as i16 - 40) * 100)
            .expect("sample");
    }
    w.finalize().expect("finish");
    p
}

fn until(p: &mut Player, what: &str, f: impl Fn(&Player) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !f(p) {
        p.tick(Instant::now());
        assert!(Instant::now() < end, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn mix_values_go_through_the_planner() {
    let mut p = player();
    assert!(mix::apply(&mut p, "preamp", 3.0));
    assert!(mix::apply(&mut p, "band3", 4.5));
    assert!(mix::apply(&mut p, "balance", -20.0));
    assert!(mix::apply(&mut p, "mode", 3.0));
    let s = mix::state(&p);
    assert_eq!(s.preamp, 3.0);
    assert_eq!(s.bands[3], 4.5);
    assert_eq!(s.balance, -20.0);
    assert_eq!(s.mode, 3);
    assert!(s.eq_on && s.limiter && !s.muted);
    // The engine got the same values (the planner sent the commands).
    until(&mut p, "engine eq", |p| {
        p.engine().snapshot().params.eq.bands[3] == 4.5
    });
}

#[test]
fn mix_volume_floor_mutes_and_steps_come_back() {
    let mut p = player();
    // -60 dB itself is not mute (as `put_volume`); below it is.
    assert!(mix::apply(&mut p, "volume", -60.0));
    assert!(!mix::state(&p).muted);
    assert!(mix::apply(&mut p, "volume", -61.0));
    let s = mix::state(&p);
    assert!(s.muted);
    assert_eq!(s.volume, mix::MUTE_DB);
    assert!(mix::apply(&mut p, "volume", -6.0));
    assert!(!mix::state(&p).muted);
    assert!(mix::apply(&mut p, "volumeStep", 0.5));
    assert_eq!(mix::state(&p).volume, -5.5);
}

#[test]
fn mix_toggles_presets_and_unknown_names() {
    let mut p = player();
    for name in ["eqOn", "bypass", "formant", "mono", "limiter"] {
        assert!(mix::apply(&mut p, name, 0.0), "{name}");
    }
    let s = mix::state(&p);
    assert!(
        !s.eq_on && s.bypass && !s.formant && s.mono && !s.limiter,
        "{s:?}"
    );
    assert!(mix::apply(&mut p, "preset", 1.0));
    assert!(mix::state(&p).bands.iter().any(|b| *b != 0.0));
    assert!(!mix::apply(&mut p, "preset", 99.0));
    assert!(!mix::apply(&mut p, "band10", 1.0));
    assert!(!mix::apply(&mut p, "nonsense", 1.0));
}

#[test]
fn trainer_values_are_clamped_to_the_egui_ranges() {
    let mut p = player();
    assert!(trainer::apply(&mut p, "start", 5.0));
    assert!(trainer::apply(&mut p, "target", 500.0));
    assert!(trainer::apply(&mut p, "step", 0.0));
    assert!(trainer::apply(&mut p, "every", 500.0));
    let s = trainer::state(&p);
    assert_eq!((s.start, s.target, s.step, s.every), (20.0, 200.0, 0.1, 99));
    assert!(trainer::apply(&mut p, "start", 60.0));
    assert!(trainer::apply(&mut p, "every", 4.0));
    let s = trainer::state(&p);
    assert_eq!((s.start, s.every), (60.0, 4));
    assert!(!trainer::apply(&mut p, "nonsense", 1.0));
}

#[test]
fn trainer_options_are_stored_and_start_needs_a_loop() {
    let mut p = player();
    assert!(trainer::apply(&mut p, "atTarget", 2.0));
    assert!(trainer::apply(&mut p, "gate", 1.0));
    assert!(trainer::apply(&mut p, "chime", 0.0));
    let s = trainer::state(&p);
    assert_eq!(s.at_target, 2);
    assert!(s.gate && !s.chime && !s.running && !s.can_start);
    // Without a loop Start does nothing.
    assert!(trainer::apply(&mut p, "toggle", 0.0));
    assert!(!trainer::state(&p).running);
}

#[test]
fn trainer_runs_with_a_loop_and_resets() {
    let (mut p, done) = rig();
    p.open(song("trainer"));
    let end = Instant::now() + Duration::from_secs(20);
    while p.view().duration < 5.0 {
        while let Ok(d) = done.try_recv() {
            p.done(d);
        }
        p.tick(Instant::now());
        assert!(Instant::now() < end, "song did not load");
        std::thread::sleep(Duration::from_millis(10));
    }
    p.set_loop(1.0, 3.0);
    assert!(trainer::state(&p).can_start);
    assert!(trainer::apply(&mut p, "gate", 1.0));
    assert!(trainer::apply(&mut p, "start", 50.0));
    assert!(trainer::apply(&mut p, "toggle", 0.0));
    let s = trainer::state(&p);
    assert!(s.running, "the gate run started");
    assert_eq!(s.gate_speed, 50.0);
    assert!(trainer::apply(&mut p, "confirm", 0.0));
    assert!(trainer::state(&p).confirmed);
    assert!(trainer::apply(&mut p, "reset", 0.0));
    assert!(!trainer::state(&p).running);
    assert_eq!(p.view().speed.percent(), 50.0);
}

/// Q26 (egui panels.rs `user_eq_presets_load_from_the_config_and_a_store_reaches_the_file`).
#[test]
fn user_eq_presets_load_from_the_config_and_a_store_reaches_the_file() {
    let dir = std::env::temp_dir().join(format!("lento-gui-qt-presets-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("dir");
    let path = dir.join("config.toml");
    std::fs::write(
        &path,
        "[eq.presets.2]\nname = \"Warm\"\npreamp_db = -1.5\nbands = [3,2,1,0,0,0,0,0,0,0]\n",
    )
    .expect("config");
    let flags = lento_config::Overrides {
        config: Some(path.clone()),
        ..Default::default()
    };
    let c = lento_config::load(&flags).expect("load").config;
    let mut p = player();
    p.load_user_presets(&c);
    let s = mix::state(&p);
    assert_eq!(s.slots.split('\n').nth(1), Some("Warm"));
    assert_eq!(s.slots.split('\n').count(), 10);
    // Recall slot 2, then store slot 3: both slots are in the file.
    assert!(mix::apply_with(
        &mut p,
        "recallPreset",
        2.0,
        Some(path.clone())
    ));
    assert_eq!(mix::state(&p).bands[0], 3.0);
    assert!(mix::apply_with(
        &mut p,
        "storePreset",
        3.0,
        Some(path.clone())
    ));
    assert!(!mix::apply_with(&mut p, "storePreset", 11.0, None));
    let end = Instant::now() + Duration::from_secs(5);
    let text = loop {
        let t = std::fs::read_to_string(&path).expect("read");
        if t.contains("[eq.presets.3]") || Instant::now() > end {
            break t;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(
        text.contains("[eq.presets.3]") && text.contains("[eq.presets.2]"),
        "{text}"
    );
    // A restart: a fresh player loads both from the file.
    let c = lento_config::load(&flags).expect("reload").config;
    let mut q = player();
    q.load_user_presets(&c);
    let names = mix::state(&q).slots;
    assert!(
        names.split('\n').nth(2).is_some_and(|n| !n.is_empty()),
        "{names}"
    );
}

#[test]
fn page_models_have_constant_texts_and_ignore_a_missing_player() {
    let mut m = mix_q::new_mix_model();
    assert_eq!(m.mode_count(), 6);
    assert_eq!(m.preset_count(), 6);
    assert_eq!(m.band_label(0).to_string(), "31.5 Hz");
    assert_eq!(m.band_label(9).to_string(), "16 kHz");
    assert_eq!(m.band_label(99).to_string(), "0 Hz");
    // SAFETY: a null player is allowed.
    unsafe { m.pin_mut().sync(std::ptr::null_mut()) };
    assert!(m.eq_on());
    let t = trainer_q::new_trainer_model();
    assert_eq!(*t.every(), 2);
}

fn page_url() -> String {
    format!(
        "file://{}/tests/gui-qt/qml/pages/PageRoot.qml",
        env!("CARGO_MANIFEST_DIR")
    )
}

#[test]
fn trainer_page_matches_golden() {
    assert_snapshot("trainer_page", &["--qml", &page_url(), "--page", "trainer"]);
}

#[test]
fn mix_page_matches_golden() {
    assert_snapshot("mix_page", &["--qml", &page_url(), "--page", "mix"]);
}

#[test]
fn trainer_gate_steps_on_a_loop_wrap_and_the_chime_reaches_the_engine() {
    let (mut p, done) = rig();
    p.open(song("gate"));
    let end = Instant::now() + Duration::from_secs(20);
    while p.view().duration < 5.0 {
        while let Ok(d) = done.try_recv() {
            p.done(d);
        }
        p.tick(Instant::now());
        assert!(Instant::now() < end, "song did not load");
        std::thread::sleep(Duration::from_millis(10));
    }
    p.set_loop(1.0, 3.0);
    for (n, v) in [
        ("gate", 1.0),
        ("start", 95.0),
        ("target", 100.0),
        ("step", 5.0),
        ("every", 1.0),
    ] {
        assert!(trainer::apply(&mut p, n, v));
    }
    assert!(trainer::apply(&mut p, "toggle", 0.0));
    assert_eq!(trainer::state(&p).gate_speed, 95.0);
    assert_eq!(p.chimes_sent(), 0);
    // A pass without a confirmed clean pass does not step.
    p.handle_event(Event::LoopWrapped { pass: 1 }, Instant::now());
    assert_eq!(trainer::state(&p).gate_speed, 95.0);
    assert!(trainer::apply(&mut p, "confirm", 0.0));
    p.handle_event(Event::LoopWrapped { pass: 2 }, Instant::now());
    assert_eq!(trainer::state(&p).gate_speed, 100.0);
    // The target is reached: one chime cue went to the engine.
    assert_eq!(p.chimes_sent(), 1);
}
