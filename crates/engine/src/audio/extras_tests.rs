// SPDX-License-Identifier: GPL-3.0-or-later
//! Playback extras (M4-13a) in live playback: the start delay is silence of its length
//! and a seek cancels it (`SPEC-LOOP-013` AC1); the loop count ends the chain exactly at
//! B (AC2); neither allocates on the real-time threads.
#![allow(clippy::unwrap_used)]

use lento_types::{LoopRegion, Quality, Time};

use super::rt;
use super::rt_tests::{Pipes, key, looped, params, song};
use super::transitions_audio::{self, Rig};
use super::worker;
use super::*;

/// Review round 1: raising the loop count during the last pass loops on, and the new
/// count is kept (`SPEC-LOOP-013` AC2).
#[test]
fn raising_the_count_in_the_last_pass_loops_on() {
    let Some(pcm) = song() else { return };
    let s = Time::from_secs;
    let mut src = looping::LoopSource::new(lento_decode::Cursor::new(pcm), 48_000, 2);
    src.seek(48_000);
    src.set_loop(Some(LoopRegion::new(s(1.0), s(1.1), s(10.0)).value), 10.0);
    src.set_count(Some(1));
    assert_eq!(src.stop_at(), Some(52_800), "one pass: the last");
    src.set_count(Some(3));
    assert_eq!(src.stop_at(), None, "loops on");
    let mut buf = vec![0.0; 2 * 512];
    let mut read = 0;
    while let lento_dsp::SourceRead::Frames(n) = lento_dsp::Source::read(&mut src, &mut buf) {
        read += n;
        assert!(read < 48_000, "never ended");
    }
    assert_eq!((src.wrapped(), src.stop_at()), (2, Some(52_800)));
    assert_eq!(read, 3 * 4_800, "three passes of 0.1 s");
}

/// The first captured frame from `from` on with sound in it.
fn first_sound(r: &Rig, from: usize) -> Option<usize> {
    let left = r.left();
    left[from..]
        .iter()
        .position(|x| x.abs() > 1e-4)
        .map(|k| k + from)
}

#[test]
fn start_delay_is_silence_of_its_length_and_a_seek_cancels_it() {
    let pcm = transitions_audio::song("start-delay", false);
    let onset = |delay: f64| {
        let p = Params {
            start_delay: delay,
            ..Params::default()
        };
        let mut r = Rig::new(&pcm, &p);
        let at = r.frames();
        r.pb.play().unwrap();
        r.run(500, |_| {});
        first_sound(&r, at).unwrap() - at
    };
    let (now, later) = (onset(0.0), onset(0.25));
    let extra = later as i64 - now as i64;
    assert!((extra - 12_000).abs() <= 48, "{extra} frames");
    // A seek during a 5 s delay plays at once.
    let p = Params {
        start_delay: 5.0,
        ..Params::default()
    };
    let mut r = Rig::new(&pcm, &p);
    let at = r.frames();
    r.pb.play().unwrap();
    r.run(200, |_| {});
    assert_eq!(first_sound(&r, at), None, "still waiting");
    r.pb.seek(Time::from_secs(1.0));
    let at = r.frames();
    r.run(200, |_| {});
    assert!(
        first_sound(&r, at).is_some(),
        "the seek cancelled the delay"
    );
}

#[test]
fn loop_count_ends_at_b_and_the_delay_does_not_allocate() {
    let Some(pcm) = song() else { return };
    let p = params(100.0);
    let mut t = Pipes::new(&p);
    let s = Time::from_secs;
    let region = LoopRegion::new(s(1.0), s(1.3), s(10.0)).value;
    let mut l = looped(Some(region), 10.0);
    l.count = Some(2);
    let st = worker::build(key(Quality::Best)).unwrap();
    let mut live = rt::live(&pcm, 1.0, st, &p, 1);
    rt::apply_loop(&mut live.chain, &l);
    t.seek(live);
    t.shared.playing.store(true, Ordering::Release);
    let (_, allocs) = lento_testkit::rt::count_allocs(|| {
        t.shared.delay.store(4_800, Ordering::Release);
        for _ in 0..60 {
            t.callback();
        }
    });
    assert_eq!(allocs, 0);
    assert!(t.stamp().ended, "the end at B was heard");
    assert_eq!(t.shared.end_gen.load(Ordering::Acquire), 1);
    assert_eq!(t.shared.end_at.load(Ordering::Relaxed), 62_400);
    assert_eq!(t.shared.delay.load(Ordering::Acquire), 0);
    while t.p.trash.pop().is_ok() {}
}
