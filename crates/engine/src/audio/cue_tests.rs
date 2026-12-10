// SPDX-License-Identifier: GPL-3.0-or-later
//! The cue (M4-17c, the trainer chime of `SPEC-TRAIN-002` AC4) in live playback on the
//! null backend: heard once at its level over the music, only while playing, cut by a
//! pause, kept across a seek waiting for its chain, and mixed without allocating.
#![allow(clippy::unwrap_used)]

use lento_types::{Quality, Time};

use super::rt;
use super::rt_tests::{Pipes, key, params};
use super::transitions_audio::{self, Rig};
use super::worker;
use super::*;

/// The song's constant level (`transitions_audio::song` without the tone).
const LEVEL: f32 = 0.25;

/// A 0.25 s, 1 kHz cue at 0.2 with 15 ms fades, at 48 kHz.
fn cue() -> Vec<f32> {
    let n = 12_000;
    (0..n)
        .map(|i| {
            let t = i as f64;
            let env = (t / 720.0).min((n as f64 - t) / 720.0).clamp(0.0, 1.0);
            (0.2 * env * (std::f64::consts::TAU * 1000.0 * t / 48_000.0).sin()) as f32
        })
        .collect()
}

/// What was heard from frame `from` on, minus the song.
fn residual(r: &Rig, from: usize) -> Vec<f32> {
    r.left()[from..].iter().map(|x| x - LEVEL).collect()
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, v| m.max(v.abs()))
}

fn playing() -> Rig {
    let pcm = transitions_audio::song("cue", false);
    let mut r = Rig::new(&pcm, &Params::default());
    r.pb.play().unwrap();
    r.run(200, |_| {});
    r
}

#[test]
fn a_cue_is_heard_once_at_its_level() {
    let mut r = playing();
    let at = r.frames();
    r.pb.play_cue(&cue(), 48_000);
    r.run(1_000, |_| {});
    let x = residual(&r, at);
    // Heard within the ring's 50 ms (+ a period), whole, and only once.
    let start = x.iter().position(|v| v.abs() > 1e-3).expect("the cue");
    assert!(start < 4_800, "{start}");
    assert!((peak(&x) - 0.2).abs() < 0.005, "{}", peak(&x));
    let energy = |x: &[f32]| x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>();
    let want = energy(&cue());
    assert!(
        (energy(&x) / want - 1.0).abs() < 0.02,
        "{}",
        energy(&x) / want
    );
    assert!(peak(&x[start + 12_100..]) < 1e-4, "once");
}

#[test]
fn no_cue_unless_playing_and_a_pause_cuts_it() {
    let mut r = playing();
    r.pb.pause();
    r.run(100, |_| {});
    r.pb.play_cue(&cue(), 48_000);
    r.pb.play().unwrap();
    r.run(100, |_| {});
    let at = r.frames();
    r.run(400, |_| {});
    assert!(peak(&residual(&r, at)) < 1e-4, "sent while paused: ignored");
    r.pb.play_cue(&cue(), 48_000);
    r.run(100, |_| {});
    r.pb.pause();
    r.run(50, |_| {});
    r.pb.play().unwrap();
    r.run(100, |_| {});
    let at = r.frames();
    r.run(400, |_| {});
    assert!(peak(&residual(&r, at)) < 1e-4, "the pause cut it");
}

/// A cue sent right after a seek (the trainer's "ramp again" at the target) plays on the
/// new chain, at any sample rate it comes in.
#[test]
fn a_cue_sent_with_a_seek_plays_on_the_new_chain() {
    let mut r = playing();
    r.pb.seek(Time::from_secs(5.0));
    let half: Vec<f32> = cue().iter().step_by(2).copied().collect();
    r.pb.play_cue(&half, 24_000);
    let at = r.frames();
    r.run(1_000, |_| {});
    // After the seek's fades (the cue starts with the new chain's first frame, < 100 ms),
    // still within the cue's 0.25 s.
    let x = &residual(&r, at)[4_800..12_000];
    assert!((peak(x) - 0.2).abs() < 0.01, "{}", peak(x));
}

/// M5-10 (`SPEC-TRAIN-002` AC4): the chime the trainer driver sends once the step to the
/// target is heard plays over the looping, stepped chain (the control-level run is
/// `lento-control`'s `trainer_chime` test).
#[test]
fn a_cue_after_the_trainer_steps_to_its_target_is_heard() {
    let pcm = transitions_audio::song("cue-trainer", false);
    let pct = |p| lento_types::Speed::from_percent(p).value;
    let settings = crate::TrainerSettings::new(pct(80.0), pct(100.0), 20.0, 1);
    let mut r = Rig::new(&pcm, &params(80.0));
    let t = Time::from_secs;
    let region = lento_types::LoopRegion::new(t(1.0), t(1.5), t(20.0)).value;
    r.pb.set_loop(&super::rt_tests::looped(Some(region), 10.0));
    r.pb.set_trainer(Some(settings));
    r.pb.seek(t(1.0));
    r.run(10, |_| {});
    r.pb.play().unwrap();
    // The first wrap (the step to 100 %) is heard after 0.5 s / 0.8 plus the latency.
    r.run(800, |_| {});
    let at = r.frames();
    r.pb.play_cue(&cue(), 48_000);
    r.run(500, |_| {});
    let x = &residual(&r, at)[..12_000];
    assert!((peak(x) - 0.2).abs() < 0.01, "{}", peak(x));
}

#[test]
fn mixing_and_replacing_a_cue_does_not_allocate() {
    let pcm = transitions_audio::song("cue-rt", false);
    let p = params(100.0);
    let mut t = Pipes::new(&p);
    let st = worker::build(key(Quality::Best)).unwrap();
    t.seek(rt::live(&pcm, 1.0, st, &p, 1));
    t.shared.playing.store(true, Ordering::Release);
    for _ in 0..5 {
        t.callback();
    }
    let (a, b): (Box<[f32]>, Box<[f32]>) = (cue().into(), cue().into());
    let (_, allocs) = lento_testkit::rt::count_allocs(|| {
        assert!(t.p.to_dsp.push(rt::ToDsp::Cue(a)).is_ok());
        for _ in 0..10 {
            t.callback();
        }
        assert!(t.p.to_dsp.push(rt::ToDsp::Cue(b)).is_ok());
        for _ in 0..10 {
            t.callback();
        }
    });
    assert_eq!(allocs, 0);
    let mut old = 0;
    while let Ok(x) = t.p.trash.pop() {
        old += usize::from(matches!(x, rt::Trash::Cue(_)));
    }
    assert_eq!(old, 1, "the replaced cue went to the trash");
}
