// SPDX-License-Identifier: GPL-3.0-or-later
//! M2-05a: the loop reader (SPEC-LOOP-001 AC5, SPEC-LOOP-002, SPEC-LOOP-003 AC4,
//! SPEC-LOOP-031 AC4) through a real chain and stretcher; M2-05a2: pre-roll (SPEC-LOOP-010).

use crate::chain_util;

use chain_util::{BLOCK, Fifo, SR, VecSource, render, warmed};
use lento_dsp::stretch::RubberBandEngine;
use lento_dsp::{Chain, LoopReader, Source, SourceRead};
use lento_testkit::signal::{channel, interleave, sine};
use lento_testkit::{
    assert_beat_intervals, assert_no_alloc, assert_no_clicks, assert_no_seam_clicks,
    audible_onsets, bpm_click_track, rt::permit_alloc,
};
use lento_types::{LoopRegion, Speed, Time};
use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

fn region(a: f64, b: f64) -> Option<LoopRegion> {
    Some(LoopRegion::new(Time::from_secs(a), Time::from_secs(b), Time::from_secs(1e3)).value)
}

fn reader(mono: &[f32], a: f64, b: f64) -> LoopReader<VecSource> {
    let mut r = LoopReader::new(VecSource::new(interleave(&[mono, mono])), SR, 2);
    r.set_loop(region(a, b));
    r
}

/// A signal whose sample is its song frame.
fn ramp(n: usize) -> Vec<f32> {
    (0..n).map(|i| i as f32).collect()
}

/// Equal-power (in, out) gains of crossfade frame `i` of `x`.
fn gains(i: usize, x: usize) -> (f32, f32) {
    ((i as f32 + 0.5) / x as f32 * FRAC_PI_2).sin_cos()
}

/// Hands the reader's frames to the chain one at a time and notes the index of each
/// frame at which the wrap counter steps.
struct Counted(LoopReader<VecSource>, Arc<AtomicU64>, u64, Vec<u64>);

impl Source for Counted {
    fn read(&mut self, out: &mut [f32]) -> SourceRead {
        let mut n = 0;
        for f in out.as_chunks_mut::<2>().0 {
            let w = self.1.load(Ordering::Acquire);
            match self.0.read(f) {
                SourceRead::Frames(_) => {}
                r if n == 0 => return r,
                _ => break,
            }
            if self.1.load(Ordering::Acquire) != w {
                self.3.push(self.2);
            }
            (self.2, n) = (self.2 + 1, n + 1);
        }
        SourceRead::Frames(n)
    }
}

/// Loop `ab` of `mono` through R3 at `speed` for `secs` of output, with `pre` s of pre-roll
/// every pass: (left, latency). Also asserts that every pass hands the stretcher exactly
/// B − A + pre-roll source frames.
fn play(mono: &[f32], (a, b): (f64, f64), pre: f64, speed: f64, secs: f64) -> (Vec<f32>, usize) {
    let mut r = reader(mono, a, b);
    r.set_pre_roll(pre, true);
    let wraps = r.wrap_counter();
    let src = Counted(r, wraps, 0, Vec::with_capacity(1024));
    let mut chain = Chain::new(src, warmed(RubberBandEngine::R3Finer));
    chain.set_speed(Speed::from_ratio(speed).value);
    let out = render(
        &mut chain,
        BLOCK,
        (secs * f64::from(SR)) as usize,
        |_, _| {},
    );
    let pass = ((b * f64::from(SR)).round() - ((a - pre) * f64::from(SR)).round()) as u64;
    let at = &chain.source_mut().3;
    assert!(
        at.len() >= 2 && at.windows(2).all(|w| w[1] - w[0] == pass),
        "passes at {speed}"
    );
    (channel(&out, 2, 0), chain.latency_frames())
}

/// SPEC-LOOP-002 AC2: no click at `wraps` seams of loop [a, b) of a 1 kHz sine, with `pre`
/// s of pre-roll every pass.
fn seams(a: f64, b: f64, wraps: usize, pre: f64) {
    let (tone, sr) = (sine(SR, b + 0.1, 1000.0, 0.5), f64::from(SR));
    for speed in [0.5, 1.0, 1.5] {
        let secs = (b + (wraps + 1) as f64 * (b - a + pre)) / speed;
        let (out, lat) = play(&tone, (a, b), pre, speed, secs);
        let seam = lat + (b * sr / speed).round() as usize;
        let period = ((b - a + pre) * sr / speed).round() as usize;
        assert_no_seam_clicks(&out, SR, seam, period, wraps);
        assert_no_clicks(&out[4800..], SR);
    }
}

/// Without and with pre-roll every pass (A and B at non-zero phases).
#[test]
fn no_seam_clicks_on_a_tone_at_50_100_150() {
    seams(0.500_3, 0.900_7, 5, 0.0);
    seams(0.500_3, 0.900_7, 3, 0.123_4);
}

#[test]
#[ignore = "the full SPEC-LOOP-002 AC2 run (100 wraps of a 2 s loop) takes minutes"]
fn no_seam_clicks_spec_length() {
    seams(0.500_3, 2.500_7, 100, 0.0);
}

/// The 240 BPM click track of [`beats`] with every sample scaled by `gain` and `lsb` × ±1
/// LSB (16 bit) of deterministic white dither added: inaudible changes that must not move
/// a measured beat (M5-01).
pub(crate) fn perturbed_clicks(gain: f32, lsb: f32) -> Vec<f32> {
    let mut seed = 12_345u32;
    bpm_click_track(SR, 2.0, 240.0, 0, 0.8)
        .into_iter()
        .map(|v| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let r = (seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0;
            v * gain + lsb * r / 32_768.0
        })
        .collect()
}

/// SPEC-LOOP-031 AC4 and SPEC-LOOP-002 AC4 on a 240 BPM click track (clicks every 0.25 s,
/// half a beat in) looped over the 4 beats [0.5, 1.5) for `passes` passes.
///
/// Beats are timed with [`audible_onsets`]: [`lento_testkit::onsets`] times the first sample above
/// -60 dBFS, which here is R3's pre-ringing about 7 ms before a click at 150 %, and
/// whether that crosses the floor flips with a 0.1 % gain change or a different CPU's
/// floating point (M5-01, CI 2026-12-03).
fn beats(clicks: &[f32], passes: usize, speeds: &[f64]) {
    let (a, b) = (0.5, 1.5);
    for &speed in speeds {
        let secs = (a + (passes as f64 + 0.1) * (b - a)) / speed;
        let on = audible_onsets(&play(clicks, (a, b), 0.0, speed, secs).0, SR);
        assert_eq!(on.len(), 2 + 4 * passes, "onsets at {speed}");
        let (beat, want) = (0.25 / speed, (b - a) / speed);
        // Interval i (onset i to i + 1) crosses a wrap when onset i is the last click of a
        // pass; onsets 0 and 1 are before A.
        let across = |i: &usize| *i >= 5 && i % 4 == 1;
        let err: Vec<f64> = on.windows(2).map(|w| (w[1] - w[0] - beat).abs()).collect();
        let inside = (1..err.len()).filter(|i| !across(i)).map(|i| err[i]);
        // From 100 % up the fixed limits; below, R3's own jitter measured inside a pass is
        // allowed on top (ADR 0001; spec changed 2026-11-12).
        let jitter = if speed >= 1.0 {
            0.0
        } else {
            inside.fold(0.0, f64::max)
        };
        if speed >= 1.0 {
            assert_beat_intervals(&on[1..], 240.0, speed, 0.002);
        }
        for i in (0..err.len()).filter(across) {
            assert!(
                err[i] <= jitter + 0.002,
                "wrap interval {i}: {} at {speed}",
                err[i]
            );
        }
        // Pass lengths count from onset 1: onset 0 is the stream's first click, where R3's
        // start-up can place it a few ms off on some CPUs (CI runner, 2026-12-03); the wrap
        // is what this test pins.
        let k = (on.len() - 2) / 4;
        let mean = (on[1 + 4 * k] - on[1]) / k as f64;
        assert!((mean - want).abs() <= 0.001, "mean pass {mean} at {speed}");
        for p in on[1..].windows(5).map(|w| w[4] - w[0]) {
            assert!((p - want).abs() <= 0.001 + jitter, "pass {p} s at {speed}");
        }
    }
}

#[test]
fn beat_and_pass_length_hold_across_the_wrap() {
    beats(
        &bpm_click_track(SR, 2.0, 240.0, 0, 0.8),
        5,
        &[0.5, 1.0, 1.5],
    );
}

/// M5-01: a 0.1 % gain change or 1 LSB of dither moved one floor-timed onset by about
/// 6 ms at 150 % (the CI failure); the measured beats must not move.
#[test]
fn beat_timing_ignores_inaudible_input_changes() {
    for (gain, lsb) in [(1.001, 0.0), (0.999, 0.0), (1.0, 1.0)] {
        beats(&perturbed_clicks(gain, lsb), 5, &[0.5, 1.5]);
    }
}

#[test]
#[ignore = "the full 100-wrap SPEC-LOOP-031 AC4 run takes minutes"]
fn beat_and_pass_length_spec_length() {
    beats(
        &bpm_click_track(SR, 2.0, 240.0, 0, 0.8),
        101,
        &[0.5, 1.0, 1.5],
    );
}

/// Read `n` frames from `r` (stereo) in `chunk`-frame reads; returns the left channel.
fn read(r: &mut LoopReader<VecSource>, n: usize, chunk: usize) -> Vec<f32> {
    let mut buf = vec![0.0; n * 2];
    let mut at = 0;
    while at < n {
        let end = (at + chunk).min(n);
        let SourceRead::Frames(k) = r.read(&mut buf[at * 2..end * 2]) else {
            panic!("read")
        };
        at += k;
    }
    channel(&buf, 2, 0)
}

/// Read `n` frames and return the last left sample.
fn take(r: &mut LoopReader<VecSource>, n: usize) -> f32 {
    read(r, n, n)[n - 1]
}

#[test]
fn chunking_never_changes_the_output() {
    let tone = sine(SR, 0.5, 1000.0, 0.5);
    let whole = read(&mut reader(&tone, 0.100_3, 0.200_7), 48_000, 48_000);
    for chunk in [1, 7, 333] {
        let out = read(&mut reader(&tone, 0.100_3, 0.200_7), 48_000, chunk);
        assert!(out == whole, "chunk {chunk}");
    }
    let pre = |r: &mut LoopReader<VecSource>| {
        r.set_pre_roll(0.05, true);
        r.seek_loop_start();
    };
    let mut r = reader(&tone, 0.100_3, 0.200_7);
    pre(&mut r);
    let whole = read(&mut r, 48_000, 48_000);
    for chunk in [1, 7, 333] {
        let mut r = reader(&tone, 0.100_3, 0.200_7);
        pre(&mut r);
        assert!(
            read(&mut r, 48_000, chunk) == whole,
            "pre-roll, chunk {chunk}"
        );
    }
}

#[test]
fn pre_roll_starts_the_first_pass_or_every_pass_before_a() {
    // A 4800, B 9600, pre-roll 2400: the first pass starts at 2400, then wraps to A.
    let mut r = reader(&ramp(48_000), 0.1, 0.2);
    let wraps = r.wrap_counter();
    r.set_pre_roll(0.05, false);
    assert_eq!(r.seek_loop_start(), Some(2400));
    assert_eq!(take(&mut r, 1), 2400.0);
    assert_eq!(take(&mut r, 9600 - 2401 + 1), 4800.0);
    // Every pass: from the next wrap on, the 480-frame fade leads into 2400 and plays it.
    r.set_pre_roll(0.05, true);
    take(&mut r, 9120 - 4801);
    let out = read(&mut r, 481, 481);
    for (i, &y) in out[..480].iter().enumerate() {
        let (g_in, g_out) = gains(i, 480);
        let want = (9120 + i) as f32 * g_out + (1920 + i) as f32 * g_in;
        assert!((y - want).abs() < 0.05, "frame {i}");
    }
    assert_eq!(out[480], 2400.0);
    assert_eq!(take(&mut r, 9120 - 2401), 9119.0);
    assert_eq!(take(&mut r, 481), 2400.0, "a pass is B - A + pre-roll");
    assert_eq!(wraps.load(Ordering::Acquire), 3);
    // Clamped at the song start: A 960 - 2400 starts at 0; the lead-in is silence.
    let mut r = reader(&ramp(48_000), 0.02, 0.2);
    r.set_pre_roll(0.05, true);
    assert_eq!(r.seek_loop_start(), Some(0));
    let out = read(&mut r, 9601, 9601);
    assert_eq!(out[0], 0.0);
    for i in 0..480 {
        let want = (9120 + i) as f32 * gains(i, 480).1;
        assert!((out[9120 + i] - want).abs() < 0.05, "frame {i}");
    }
    assert_eq!(out[9600], 0.0);
    assert_eq!(read(&mut r, 2, 2)[1], 2.0);
    // Range 0-10 s, NaN ignored; without a loop nothing moves.
    r.set_pre_roll(f64::NAN, true);
    r.set_pre_roll(99.0, true);
    r.set_loop(region(20.0, 21.0));
    assert_eq!(r.seek_loop_start(), Some(480_000));
    r.set_loop(None);
    assert_eq!(r.seek_loop_start(), None);
}

#[test]
fn fade_into_silence_at_the_song_end_and_before_the_song_start() {
    // B past the decoded end (47 800): the tail runs out into silence, then A (38 400).
    let mut r = reader(&ramp(47_800), 0.8, 1.0);
    r.seek(47_000);
    let out = read(&mut r, 1001, 1001); // 520 frames, the 480-frame fade, A
    for i in 280..480 {
        assert!((out[520 + i] - (37_920 + i) as f32 * gains(i, 480).0).abs() < 0.05);
    }
    assert_eq!(out[1000], 38_400.0);
    // The song ends before the fade would start: wrap from there.
    let mut r = reader(&ramp(47_000), 0.8, 1.0);
    r.seek(46_900);
    assert_eq!(take(&mut r, 581), 38_400.0);
    // A (240) < x (480): the first 240 lead-in frames are silence, the rest frames 0..240.
    let mut r = reader(&ramp(48_000), 0.005, 0.06);
    r.seek(2000);
    let out = read(&mut r, 881, 881);
    for i in 0..480 {
        let (g_in, g_out) = gains(i, 480);
        let lead = if i < 240 { 0.0 } else { (i - 240) as f32 };
        let want = (2400 + i) as f32 * g_out + lead * g_in;
        assert!((out[400 + i] - want).abs() < 0.05, "frame {i}");
    }
    assert_eq!(out[880], 240.0);
}

#[test]
fn changes_apply_at_the_next_wrap_and_a_b_behind_wraps_at_once() {
    let mut r = reader(&ramp(48_000), 0.1, 0.2);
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
    // A playhead before A is not looping yet: a loop set wholly behind it is not entered.
    let mut r = reader(&ramp(48_000), 0.5, 0.6);
    take(&mut r, 7000);
    r.set_loop(region(0.05, 0.1));
    assert_eq!(take(&mut r, 1000), 7999.0);

    {
        let mut r = reader(&ramp(48_000), 0.1, 0.2); // A 4800, B 9600, fade from 9120
        let wraps = r.wrap_counter();
        r.seek(9000);
        take(&mut r, 320); // 200 frames into the fade
        r.set_loop(region(0.15, 0.3)); // A 7200, B 14 400: from the next pass
        assert_eq!(take(&mut r, 281), 4800.0);
        take(&mut r, 13_920 - 4801);
        assert_eq!(take(&mut r, 481), 7200.0);
        // Cleared mid-fade: the fade still lands on the old A, then no more wraps.
        r.seek(13_900);
        take(&mut r, 220);
        r.set_loop(None);
        assert_eq!(take(&mut r, 281), 7200.0);
        take(&mut r, 20_000);
        assert_eq!(wraps.load(Ordering::Acquire), 3);
        // A seek mid-fade drops the fade.
        r.set_loop(region(0.1, 0.2));
        r.seek(9000);
        take(&mut r, 220);
        r.seek(1000);
        assert_eq!(take(&mut r, 1), 1000.0);
    }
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
        for i in 0..500 {
            match i {
                100 => chain.source_mut().set_loop(r1),
                200 => chain.source_mut().set_loop(r2), // may put B behind the playhead
                300 => chain.source_mut().set_crossfade_ms(20.0),
                350 => {
                    chain.source_mut().set_pre_roll(0.05, true);
                    chain.source_mut().seek_loop_start();
                }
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
