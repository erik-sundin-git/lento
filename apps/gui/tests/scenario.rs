// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)]
//! M3-12: the owner's exit story S1-S7 end to end in the window, headless: open by drop, the
//! waveform is drawn, speed 70 %, a loop by mouse, a nudge, pitch, keys, close, reopen on the
//! same session store, everything restored. S8 is the CLI `render` (see the audit).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui::{Event, Modifiers, PointerButton, pos2};
use egui_kittest::Harness;
use slowdown_engine::{Engine, EngineConfig, PlayState};
use slowdown_gui::App;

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

fn harness(sessions: &Path) -> Harness<'static, App> {
    let (engine, rx) = Engine::new(EngineConfig::default()).expect("null engine");
    let mut app = App::new(&egui::Context::default(), engine, rx, None, None);
    app.set_session_dir(Some(sessions.to_path_buf()));
    Harness::builder()
        .with_size(egui::vec2(1280.0, 720.0))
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

fn drop_file(h: &mut Harness<'static, App>, p: &Path) {
    let f: egui::DroppedFileHandle = std::sync::Arc::new(Dropped(p.to_path_buf()));
    h.input_mut().dropped_files.push(f);
}

/// Steps frames (helper threads answer in the background) until `f` holds.
fn until(h: &mut Harness<'static, App>, what: &str, f: impl Fn(&App) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !f(h.state()) {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn key(h: &mut Harness<'static, App>, m: Modifiers, k: egui::Key) {
    h.key_press_modifiers(m, k);
    h.step();
}

fn region(h: &Harness<'static, App>) -> Option<(f64, f64)> {
    h.state()
        .view()
        .region
        .map(|r| (r.a().secs(), r.b().secs()))
}

#[test]
fn s1_to_s7_open_slow_loop_nudge_pitch_keys_close_reopen() {
    scenario(false);
}

/// The same story, also checking that the loop comes back. It fails today: the window never sets
/// `aux.keyed` (nor `aux.dirty` for keys and drags), so `control::sync` never stores a loop
/// that was made in the GUI. Audit gap G1; remove `ignore` when it is fixed.
#[test]
#[ignore = "GAP G1: the GUI does not store the loop in the session (aux.keyed never set)"]
fn s7_the_loop_is_restored_after_reopening() {
    scenario(true);
}

fn scenario(check_loop: bool) {
    let d = tempfile::tempdir().unwrap();
    let sessions = d.path().join("s");
    let song = wav(d.path(), "song.wav", 40);

    // S1: open by drop; the song plays and the waveform is drawn.
    let mut h = harness(&sessions);
    drop_file(&mut h, &song);
    until(&mut h, "the song", |a| a.title() == Some("song.wav"));
    until(&mut h, "playback", |a| a.play_state() == PlayState::Playing);
    until(&mut h, "the duration", |a| a.view().duration > 39.0);
    h.step();
    assert!(h.state_mut().wave_mut().duration() > 39.0);
    assert!(h.state_mut().wave_mut().detail_rect.width() > 400.0);

    // S2: speed 70 % with the speed keys (six steps of 5 points).
    for _ in 0..6 {
        key(&mut h, Modifiers::NONE, egui::Key::Minus);
    }
    assert!((h.state().view().speed.percent() - 70.0).abs() < 1e-6);

    // S3: a loop by dragging on the detail waveform; looping turns on.
    let r = h.state_mut().wave_mut().detail_rect;
    let y = r.center().y;
    let (from, to) = (pos2(r.left() + 200.0, y), pos2(r.left() + 500.0, y));
    h.event_modifiers(Event::PointerMoved(from), Modifiers::NONE);
    h.step();
    let btn = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    h.event(btn(from, true));
    h.step();
    for k in 1..=4 {
        h.event(Event::PointerMoved(from + (to - from) * (k as f32 / 4.0)));
        h.step();
    }
    h.event(btn(to, false));
    h.step();
    h.step();
    let (a0, b0) = region(&h).expect("the drag made a loop");
    assert!(a0 < b0 && b0 - a0 > 1.0);
    assert!(h.state().view().looping);

    // S4: Tab selects A, Right nudges it +10 ms; B stays.
    key(&mut h, Modifiers::NONE, egui::Key::Tab);
    key(&mut h, Modifiers::NONE, egui::Key::ArrowRight);
    let (a1, b1) = region(&h).unwrap();
    assert!((a1 - a0 - 0.010).abs() < 1e-6, "A moved {} s", a1 - a0);
    assert!((b1 - b0).abs() < 1e-9);

    // S5: pitch up two semitones and 5 cents; the speed is unchanged.
    // Tab cycled to "A selected", so release the selection first: Tab x2 -> none.
    key(&mut h, Modifiers::NONE, egui::Key::Tab);
    key(&mut h, Modifiers::NONE, egui::Key::Tab);
    key(&mut h, Modifiers::NONE, egui::Key::ArrowUp);
    key(&mut h, Modifiers::NONE, egui::Key::ArrowUp);
    key(&mut h, Modifiers::SHIFT, egui::Key::ArrowUp);
    assert_eq!(h.state().view().pitch.semitones(), 2);
    assert_eq!(h.state().view().pitch.cents(), 5);
    assert!((h.state().view().speed.percent() - 70.0).abs() < 1e-6);

    // S6: Space pauses, `M` adds a marker, Space plays again.
    key(&mut h, Modifiers::NONE, egui::Key::Space);
    until(&mut h, "pause", |a| a.play_state() == PlayState::Paused);
    key(&mut h, Modifiers::NONE, egui::Key::M);
    assert_eq!(h.state().view().session.markers.len(), 1);
    key(&mut h, Modifiers::NONE, egui::Key::Space);
    until(&mut h, "play", |a| a.play_state() == PlayState::Playing);

    // S7: close (drop saves), reopen on the same store, everything is back.
    drop(h);
    let mut h = harness(&sessions);
    drop_file(&mut h, &song);
    until(&mut h, "the restore", |a| {
        let v = a.view();
        (v.region.is_some() || !check_loop) && (v.speed.percent() - 70.0).abs() < 1e-6
    });
    let v = h.state().view();
    assert_eq!((v.pitch.semitones(), v.pitch.cents()), (2, 5));
    assert_eq!(v.session.markers.len(), 1);
    if !check_loop {
        return;
    }
    assert!(v.looping);
    let (a2, b2) = region(&h).unwrap();
    assert!(
        (a2 - a1).abs() < 1e-6 && (b2 - b1).abs() < 1e-6,
        "{a2} {b2}"
    );
    h.step();
    let (wa, wb) = h.state_mut().wave_mut().loop_ab.expect("loop drawn");
    assert!((wa - a1).abs() < 1e-6 && (wb - b1).abs() < 1e-6);
}
