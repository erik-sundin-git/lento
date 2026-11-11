// SPDX-License-Identifier: GPL-3.0-or-later
//! M2-05a: the loop reader (SPEC-LOOP-001 AC5, SPEC-LOOP-002, SPEC-LOOP-003 AC4,
//! SPEC-LOOP-031 AC4) through a real chain and stretcher.

mod chain_util;

use chain_util::{BLOCK, Fifo, SR, VecSource, render, warmed};
use slowdown_dsp::stretch::RubberBandEngine;
use slowdown_dsp::{Chain, LoopReader, Source, SourceRead};
use slowdown_testkit::signal::{channel, interleave, sine};
use slowdown_testkit::{
    assert_beat_intervals, assert_no_alloc, assert_no_clicks, assert_no_seam_clicks,
    bpm_click_track, onset_tolerance, onsets, rt::permit_alloc,
};
use slowdown_types::{LoopRegion, Speed, Time};
use std::sync::atomic::Ordering;

fn region(a: f64, b: f64) -> Option<LoopRegion> {
    Some(LoopRegion::new(Time::from_secs(a), Time::from_secs(b), Time::from_secs(1e3)).value)
}

fn reader(mono: &[f32], a: f64, b: f64) -> LoopReader<VecSource> {
    let mut r = LoopReader::new(VecSource::new(interleave(&[mono, mono])), SR, 2);
    r.set_loop(region(a, b));
    r
}

/// Loop `ab` of `mono` through R3 at `speed` for `secs` of output: (left, wraps, latency).
fn play(mono: &[f32], (a, b): (f64, f64), speed: f64, secs: f64) -> (Vec<f32>, u64, usize) {
    let r = reader(mono, a, b);
    let wraps = r.wrap_counter();
    let mut chain = Chain::new(r, warmed(RubberBandEngine::R3Finer));
    chain.set_speed(Speed::from_ratio(speed).value);
    let out = render(
        &mut chain,
        BLOCK,
        (secs * f64::from(SR)) as usize,
        |_, _| {},
    );
    let lat = chain.latency_frames();
    (channel(&out, 2, 0), wraps.load(Ordering::Acquire), lat)
}

#[test]
fn no_seam_clicks_on_a_tone_at_50_100_150() {
    let (a, b) = (0.500_3, 0.900_7); // non-zero phases of a 1 kHz sine
    let (tone, sr) = (sine(SR, 2.0, 1000.0, 0.5), f64::from(SR));
    for speed in [0.5, 1.0, 1.5] {
        let (out, wraps, lat) = play(&tone, (a, b), speed, (b + 10.0 * (b - a)) / speed);
        assert!(wraps >= 10, "{wraps} wraps at {speed}");
        let seam = lat + (b * sr / speed).round() as usize;
        assert_no_seam_clicks(&out, SR, seam, ((b - a) * sr / speed).round() as usize, 9);
        assert_no_clicks(&out[4800..], SR);
    }
}

#[test]
fn beat_and_pass_length_hold_across_the_wrap() {
    // 240 BPM: clicks every 0.25 s, half a beat in; the loop is 4 beats.
    let clicks = bpm_click_track(SR, 3.0, 240.0, 0, 0.8);
    let (a, b) = (0.5, 1.5);
    for speed in [0.5, 1.0, 1.5] {
        let (out, wraps, _) = play(&clicks, (a, b), speed, (a + 9.0 * (b - a)) / speed);
        assert!(wraps >= 8, "{wraps} wraps at {speed}");
        let on = onsets(&out, SR);
        // R3 places single clicks up to ±4 ms off at 50 %, inside a pass as much as across
        // the wrap (ADR 0001): the spec's 2 ms holds from 100 % up; 50 % gets the ADR's 5 ms.
        let exact = speed >= 1.0;
        let tol = if exact { 0.002 } else { onset_tolerance(speed) };
        assert_beat_intervals(&on, 240.0, speed, tol); // SPEC-LOOP-031 AC4
        // SPEC-LOOP-002 AC4: a pass (4 beats) is (B − A) / speed ± 1 ms; at 50 % on average.
        let (want, k) = ((b - a) / speed, (on.len() - 1) / 4);
        let mean = (on[4 * k] - on[0]) / k as f64;
        for p in on
            .windows(5)
            .map(|w| w[4] - w[0])
            .filter(|_| exact)
            .chain([mean])
        {
            assert!((p - want).abs() <= 0.001, "pass {p} s at {speed}");
        }
    }
}

/// Read `n` frames from `r` (stereo) and return the last left sample.
fn take(r: &mut LoopReader<VecSource>, n: usize) -> f32 {
    let mut buf = vec![0.0; n * 2];
    let mut at = 0;
    while at < n {
        let SourceRead::Frames(k) = r.read(&mut buf[at * 2..]) else {
            panic!("read")
        };
        at += k;
    }
    buf[n * 2 - 2]
}

#[test]
fn changes_apply_at_the_next_wrap_and_a_b_behind_wraps_at_once() {
    let ramp: Vec<f32> = (0..48_000).map(|i| i as f32).collect(); // sample = song frame
    let mut r = reader(&ramp, 0.1, 0.2);
    let wraps = r.wrap_counter();
    take(&mut r, 7000);
    // A and B change mid-pass: the pass now ends at the new B, then goes to the new A.
    r.set_loop(region(0.05, 0.3));
    take(&mut r, 14_400 - 480 - 7000);
    assert_eq!(wraps.load(Ordering::Acquire), 0);
    assert_eq!(take(&mut r, 481), 2400.0); // 10 ms crossfade, then A itself
    assert_eq!(wraps.load(Ordering::Acquire), 1);
    // B nudged to within a crossfade of the playhead (2401 >= 2640 - 600): wraps at once;
    // 20 ms is cut to a quarter of the 50 ms loop (600 frames).
    r.set_crossfade_ms(20.0);
    r.set_loop(region(0.005, 0.055));
    assert_eq!(take(&mut r, 601), 240.0);
    r.set_crossfade_ms(10.0);
    assert_eq!(wraps.load(Ordering::Acquire), 2);
    // A loop behind a playhead that is not looping is not entered (SPEC-LOOP-001 AC5).
    r.set_loop(None);
    take(&mut r, 20_000);
    r.set_loop(region(0.1, 0.2));
    take(&mut r, 100);
    assert_eq!(wraps.load(Ordering::Acquire), 2);
}

#[test]
fn process_never_allocates_through_wraps_and_loop_changes() {
    let tone = sine(SR, 2.0, 440.0, 0.5);
    let mut chain = Chain::new(reader(&tone, 0.3, 0.5), warmed(RubberBandEngine::R3Finer));
    chain.set_speed(Speed::from_percent(70.0).value);
    let wraps = chain.source_mut().wrap_counter();
    let mut buf = vec![0.0f32; BLOCK * 2];
    let (r1, r2) = (region(0.2, 0.4), region(0.25, 0.35));
    permit_alloc(|| chain.process(&mut buf)); // first call after build
    assert_no_alloc(|| {
        for i in 0..400 {
            match i {
                100 => chain.source_mut().set_loop(r1),
                200 => chain.source_mut().set_loop(r2), // may put B behind the playhead
                300 => chain.source_mut().set_crossfade_ms(20.0),
                _ => {}
            }
            chain.process(&mut buf);
        }
    });
    assert!(wraps.load(Ordering::Acquire) >= 8);
}

#[test]
fn the_stretcher_is_never_reset_on_a_wrap() {
    let tone = sine(SR, 1.0, 440.0, 0.5);
    let mut chain = Chain::new(reader(&tone, 0.1, 0.2), Fifo::new(true));
    chain.set_speed(Speed::from_percent(90.0).value);
    render(&mut chain, BLOCK, SR as usize, |_, _| {});
    assert!(chain.source_mut().wrap_counter().load(Ordering::Acquire) >= 5);
    assert_eq!(chain.stretcher().resets, 0);
}
