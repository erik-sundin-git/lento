// SPDX-License-Identifier: GPL-3.0-or-later
//! M2-05b: the gap and count-in stage (SPEC-LOOP-011, SPEC-LOOP-012, SPEC-LOOP-032).

use crate::chain_util;
use crate::loop_reader::perturbed_clicks;

use chain_util::{BLOCK, Fifo, SR, VecSource, render, run_to, warmed};
use lento_dsp::stretch::{RubberBandEngine, Stretcher};
use lento_dsp::{Chain, GapLen, LoopReader};
use lento_testkit::signal::{channel, interleave, sine};
use lento_testkit::{assert_no_alloc, assert_no_clicks, audible_onsets, bpm_click_track};
use lento_types::{LoopRegion, Speed, Time};

fn chain<S: Stretcher>(mono: &[f32], (a, b): (f64, f64), s: S) -> Chain<LoopReader<VecSource>, S> {
    let mut r = LoopReader::new(VecSource::new(interleave(&[mono, mono])), SR, 2);
    let d = Time::from_secs(1e3);
    r.set_loop(Some(
        LoopRegion::new(Time::from_secs(a), Time::from_secs(b), d).value,
    ));
    Chain::new(r, s)
}

/// Runs of exact zeros longer than 100 frames: (start, length).
fn silences(x: &[f32]) -> Vec<(usize, usize)> {
    let mut runs = Vec::new();
    let mut at = 0;
    while at < x.len() {
        let n = x[at..].iter().take_while(|&&v| v == 0.0).count();
        if n > 100 {
            runs.push((at, n));
        }
        at += n.max(1);
    }
    runs
}

fn region(a: f64, b: f64) -> Option<LoopRegion> {
    let d = Time::from_secs(1e3);
    Some(LoopRegion::new(Time::from_secs(a), Time::from_secs(b), d).value)
}

fn rc(t: f64) -> f32 {
    (0.5 - 0.5 * (std::f64::consts::PI * t).cos()) as f32
}

#[test]
fn the_gap_is_silence_in_output_time_between_fades() {
    // DC through the pass-through stretcher: the output is the gain itself (x 0.5).
    let mut c = chain(&[0.5; 96_000], (0.5, 1.0), Fifo::new(true));
    c.set_gap(GapLen::Seconds(0.25));
    let out = channel(&render(&mut c, BLOCK, 96_000, |_, _| {}), 2, 0);
    let seam = c.latency_frames() + 48_000 - 480; // the wrap crossfade starts at B - 10 ms
    // Two wraps: 12 000 silent frames (the fade-in's first frame is 0 too).
    assert_eq!(
        silences(&out)[1..],
        [(seam, 12_001), (seam + 36_000, 12_001)]
    );
    for m in 1..=480 {
        let want = 0.5 * rc(m as f64 / 480.0);
        assert!((out[seam - m] - want).abs() < 1e-6, "fade-out {m}");
    }
    let resume = seam + 12_000;
    for i in 0..480 {
        let (g_in, g_out) = ((i as f32 + 0.5) / 480.0 * std::f32::consts::FRAC_PI_2).sin_cos();
        let want = 0.5 * (g_in + g_out) * rc(i as f64 / 480.0);
        assert!((out[resume + i] - want).abs() < 1e-6, "fade-in {i}");
    }
    assert_eq!(out[resume + 480], 0.5, "A at full level");
}

#[test]
fn no_clicks_at_the_gap_edges_and_chunking_never_changes_the_output() {
    let tone = sine(SR, 1.0, 1000.0, 0.5);
    let run = |block: usize| {
        let mut c = chain(&tone, (0.300_3, 0.500_7), Fifo::new(true));
        c.set_beat_secs(0.05);
        c.set_gap(GapLen::Beats(1.5));
        c.set_count_in(3, true);
        c.source_mut().seek_loop_start();
        c.start_count_in();
        let mut out = Vec::new();
        run_to(&mut c, &mut out, block, 30_000, |_, _| {});
        c.source_mut().set_loop(region(0.2, 0.33)); // the stream frame it applies at is fixed
        run_to(&mut c, &mut out, block, 72_000, |_, _| {});
        out
    };
    let whole = run(BLOCK);
    for block in [1, 37, 4096] {
        assert!(run(block) == whole, "block {block}");
    }
    // Without clicks: no click at any fade (the count-in clicks would be found).
    let mut c = chain(&tone, (0.300_3, 0.500_7), Fifo::new(true));
    c.set_gap(GapLen::Seconds(0.1));
    let out = channel(&render(&mut c, BLOCK, 72_000, |_, _| {}), 2, 0);
    assert!(silences(&out).len() >= 4);
    assert_no_clicks(&out[4800..], SR);
}

/// SPEC-LOOP-032 AC3 and SPEC-LOOP-011 AC3 on a 240 BPM click track (clicks half a beat
/// in), looped over the 4 beats [0.5, 1.5): the interval across each gap is one beat plus
/// the gap in output time.
#[test]
fn beats_keep_time_across_the_gap() {
    gap_beats(
        &bpm_click_track(SR, 2.0, 240.0, 0, 0.8),
        &[
            (0.5, GapLen::Beats(2.0), 1.0, 0.0),
            (1.0, GapLen::Beats(2.0), 0.5, 0.0),
            (1.5, GapLen::Beats(2.0), 0.5 / 1.5, 0.0),
            (1.5, GapLen::Seconds(0.3), 0.3, 0.0),
            (1.0, GapLen::Beats(2.0), 0.5, 0.25), // pre-roll every pass: 1 more click a pass
        ],
    );
}

/// M5-01: inaudible input changes (0.1 % gain, 1 LSB dither) must not move a measured
/// beat; with floor-timed onsets they moved one by about 7 ms at 150 % (the CI failure).
#[test]
fn gap_beat_timing_ignores_inaudible_input_changes() {
    for (gain, lsb) in [(1.001, 0.0), (0.999, 0.0), (1.0, 1.0)] {
        gap_beats(
            &perturbed_clicks(gain, lsb),
            &[(1.5, GapLen::Beats(2.0), 0.5 / 1.5, 0.0)],
        );
    }
}

/// (speed, gap, gap in output s, pre-roll s) cases of [`beats_keep_time_across_the_gap`].
type GapCase = (f64, GapLen, f64, f64);

/// Beats are timed with [`audible_onsets`], not floor-timed [`lento_testkit::onsets`],
/// which reads R3's pre-ringing and flips by several ms with inaudible changes (M5-01).
fn gap_beats(clicks: &[f32], cases: &[GapCase]) {
    for &(speed, gap, secs, pre) in cases {
        let mut c = chain(clicks, (0.5, 1.5), warmed(RubberBandEngine::R3Finer));
        c.source_mut().set_pre_roll(pre, true);
        c.set_speed(Speed::from_ratio(speed).value);
        c.set_beat_secs(0.25);
        c.set_gap(gap);
        let pass = (1.0 + pre) / speed + secs;
        let n = ((0.5 / speed + 3.05 * pass) * f64::from(SR)) as usize;
        let on = audible_onsets(&channel(&render(&mut c, BLOCK, n, |_, _| {}), 2, 0), SR);
        let m = if pre > 0.0 { 5 } else { 4 };
        assert_eq!(on.len(), 2 + m * 3, "onsets at {speed}");
        let beat = 0.25 / speed;
        let across = |i: usize| on[i + 1] - on[i] > 1.5 * beat;
        let err = |i: usize| {
            let want = if across(i) { beat + secs } else { beat };
            (on[i + 1] - on[i] - want).abs()
        };
        let jitter = match speed < 1.0 {
            true => (1..on.len() - 1)
                .filter(|&i| !across(i))
                .map(err)
                .fold(0.0, f64::max),
            false => 0.0,
        };
        // From interval 1: interval 0 starts at the stream's first click, which R3's start-up
        // can place a few ms off on some CPUs (CI runner, 2026-12-03); the gap is what counts.
        for i in 1..on.len() - 1 {
            assert!(
                err(i) <= jitter + 0.002,
                "interval {i}: {} at {speed}",
                err(i)
            );
        }
    }
}

/// SPEC-LOOP-012 AC3/AC5: the last click is one beat before A's audible onset, at the
/// start and before every pass, for both R3 engines (M2-05b3: placed with the engine's
/// onset bias). The track's own clicks check it: the first one after A is 0.125 s (song
/// time) after A.
///
/// A count-in started mid-stream waits for the old audio still in the stretcher: the last click
/// is one beat before the output frame that plays A.
#[test]
fn count_in_ends_one_beat_before_a() {
    let clicks = bpm_click_track(SR, 2.0, 240.0, 0, 0.8);
    // With pre-roll every pass the clicks still end one beat before A (owner decision
    // 2026-11-12); the pre-roll (one click) plays under the last beat.
    // Every speed once, and both pre-roll settings at 50 % (the tightest case for R3 short).
    let cases = [(0.5, 0.0), (0.5, 0.25), (1.0, 0.0), (1.5, 0.25)];
    for engine in [RubberBandEngine::R3Finer, RubberBandEngine::R3Short] {
        for (speed, pre) in cases {
            let mut c = chain(&clicks, (0.5, 1.5), warmed(engine));
            c.source_mut().set_pre_roll(pre, true);
            c.source_mut().seek_loop_start();
            c.set_speed(Speed::from_ratio(speed).value);
            c.set_beat_secs(0.25);
            c.set_count_in(4, true);
            c.start_count_in();
            let beat = 0.25 / speed;
            let n = (27.3 * beat * f64::from(SR)) as usize;
            let out = channel(&render(&mut c, BLOCK, n, |_, _| {}), 2, 0);
            let mut on = audible_onsets(&out, SR);
            // R3 short doubles some transients at 50% (a second burst 40 ms later).
            on.dedup_by(|t, first| *t - *first < 0.06);
            let at = format!("{engine:?} at {speed}, pre-roll {pre}");
            let g = if pre > 0.0 { 9 } else { 8 };
            assert_eq!(on.len(), 3 * g + 4, "onsets, {at}: {on:?}");
            let lat = c.latency_frames() as f64 / f64::from(SR);
            assert!((on[0] - lat).abs() <= 0.002, "first click {}, {at}", on[0]);
            // R3 short spreads single transients by ±2.7 ms (p10-p90) at 50%: no fixed
            // calibration gets every pass within 2 ms there (measured: -2.2 to +1.3 ms).
            // ±3 ms for R3 short below 100%: owner decision 2026-11-13.
            let short = matches!(engine, RubberBandEngine::R3Short) && speed < 1.0;
            let tol = if short { 0.003 } else { 0.002 };
            for p in 0..3 {
                let k = &on[g * p..g * p + 4];
                for j in 0..3 {
                    let d = k[j + 1] - k[j] - beat;
                    assert!(d.abs() <= 0.001, "pass {p} click {j}: {d}, {at}");
                }
                let d = on[g * p + g - 4] - 0.125 / speed - (k[3] + beat);
                assert!(d.abs() <= tol, "pass {p}: A {d:+.4} s, {at}");
            }
        }
    }

    {
        let clicks = bpm_click_track(SR, 2.0, 240.0, 0, 0.8);
        let mut c = chain(&clicks, (0.5, 1.5), warmed(RubberBandEngine::R3Finer));
        let mut out = Vec::new();
        run_to(&mut c, &mut out, BLOCK, 21_600, |_, _| {}); // 0.45 s: clicks at 0.125, 0.375
        c.set_beat_secs(0.25);
        c.set_count_in(4, false);
        c.source_mut().seek_loop_start();
        c.start_count_in();
        run_to(&mut c, &mut out, BLOCK, 21_600 + 72_000, |_, _| {});
        let on = audible_onsets(&channel(&out, 2, 0), SR);
        assert!(on.len() >= 7 && on[2] > 0.45, "{on:?}");
        for i in 2..5 {
            assert!(
                (on[i + 1] - on[i] - 0.25).abs() <= 0.002,
                "click {i}: {on:?}"
            );
        }
        assert!((on[6] - 0.125 - on[5] - 0.25).abs() <= 0.002, "A: {on:?}");
    }
}

/// No allocation through gap and count-in changes; huge beat lengths are clamped: no
/// overflow (fix from review).
#[test]
fn process_never_allocates_with_gap_and_count_in() {
    let tone = sine(SR, 2.0, 440.0, 0.5);
    let mut c = chain(&tone, (0.3, 0.5), warmed(RubberBandEngine::R3Finer));
    c.set_speed(Speed::from_percent(70.0).value);
    let mut buf = vec![0.0f32; BLOCK * 2];
    lento_testkit::rt::permit_alloc(|| c.process(&mut buf));
    assert_no_alloc(|| {
        for i in 0..400 {
            match i {
                0 => {
                    c.set_beat_secs(0.1);
                    c.set_count_in(4, true);
                    c.start_count_in();
                }
                100 => c.set_gap(GapLen::Beats(3.0)),
                200 => c.set_gap(GapLen::Seconds(0.2)),
                300 => c.set_count_in(0, false),
                _ => {}
            }
            c.process(&mut buf);
        }
    });

    {
        let mut c = chain(&[0.5; 9600], (0.05, 0.1), Fifo::new(true));
        c.set_beat_secs(1e300);
        c.set_count_in(8, true);
        c.set_gap(GapLen::Beats(256.0));
        c.set_speed(Speed::from_percent(20.0).value);
        render(&mut c, BLOCK, 48_000, |_, _| {});
    }
}

/// SPEC-LOOP-011 AC2 and SPEC-LOOP-002: the fades follow the wrap crossfade (5 and 20 ms)
/// in output time at 50/100/150%, and A plays at full level.
#[test]
fn fades_follow_the_crossfade_and_a_plays_at_full_level() {
    for speed in [0.5, 1.0, 1.5] {
        for ms in [5.0, 20.0] {
            let mut c = chain(
                &[0.5; 96_000],
                (0.5, 1.0),
                warmed(RubberBandEngine::R3Finer),
            );
            c.set_speed(Speed::from_ratio(speed).value);
            c.source_mut().set_crossfade_ms(ms);
            c.set_gap(GapLen::Seconds(0.1));
            let n = ((1.0 / speed + 0.3) * f64::from(SR)) as usize;
            let out = channel(&render(&mut c, BLOCK, n, |_, _| {}), 2, 0);
            let (at, len) = silences(&out)[1];
            let x = ms * 48.0 / speed; // the crossfade in output frames
            let mid = 0.5 * rc(0.5);
            let fade_out = out[at - (x / 2.0).round() as usize];
            assert!(
                (fade_out - mid).abs() < 0.03,
                "{speed} {ms}: fade-out {fade_out}"
            );
            let a = at + len + x.ceil() as usize;
            // Never below 0.5: R3 smears the equal-power bump (<= 0.71) a few ms past A.
            for (i, &y) in out[a..a + 200].iter().enumerate() {
                assert!((0.495..0.75).contains(&y), "{speed} {ms}: A + {i} at {y}");
            }
        }
    }
}

/// A 50 ms loop at 200% through a stretcher swap: every wrap still gets its gap.
#[test]
fn every_wrap_gets_its_gap_through_a_swap() {
    let tone = sine(SR, 1.0, 440.0, 0.5);
    let mut c = chain(&tone, (0.5, 0.55), warmed(RubberBandEngine::R3Finer));
    c.set_speed(Speed::from_ratio(2.0).value);
    c.set_gap(GapLen::Seconds(0.05));
    let spare = warmed(RubberBandEngine::R3Short);
    let mut out = Vec::new();
    run_to(&mut c, &mut out, BLOCK, 24_000, |_, _| {});
    assert!(c.swap_stretcher(spare).is_ok());
    run_to(&mut c, &mut out, BLOCK, 120_000, |_, _| {});
    let gaps = &silences(&channel(&out, 2, 0))[1..];
    assert!(gaps.len() >= 25, "{} gaps", gaps.len());
    for w in gaps.windows(2) {
        assert_eq!(w[1].1, w[0].1, "{gaps:?}");
        assert!(w[1].0 - w[0].0 <= 3600 + 2, "a gap was dropped: {gaps:?}");
    }
}

/// A count-in that needs no gap (pre-roll at least as long as the count-in) still plays,
/// for a mid-stream start seam and on every wrap at 150% with a 5 ms crossfade (fix
/// from the round-2 review: the seam was popped a slice late and skipped as stale).
#[test]
fn a_count_in_inside_the_pre_roll_is_not_dropped() {
    let mut clicks = bpm_click_track(SR, 2.0, 240.0, 0, 0.8); // 0.125 + 0.25 k
    let a = 0.75;
    clicks[..(a * f64::from(SR)) as usize].fill(0.0); // silent pre-roll
    for (speed, every) in [(1.0, false), (1.5, true)] {
        let mut c = chain(&clicks, (a, a + 1.0), warmed(RubberBandEngine::R3Finer));
        c.source_mut().set_crossfade_ms(5.0);
        c.set_speed(Speed::from_ratio(speed).value);
        let mut out = Vec::new();
        run_to(&mut c, &mut out, BLOCK, 21_637, |_, _| {}); // mid-block
        c.source_mut().set_pre_roll(a, every); // A - pre-roll = 0: 0.75 s > 2 beats
        c.set_beat_secs(0.25);
        c.set_count_in(2, every);
        c.source_mut().seek_loop_start();
        c.start_count_in();
        let passes = if every { 3 } else { 1 };
        let end = 21_637 + (passes as f64 * (a + 1.0) / speed * f64::from(SR)) as usize;
        run_to(&mut c, &mut out, BLOCK, end, |_, _| {});
        let on = audible_onsets(&channel(&out, 2, 0), SR);
        let beat = 0.25 / speed;
        for p in 0..passes {
            let (c0, c1, t0) = (on[6 * p], on[6 * p + 1], on[6 * p + 2]);
            assert!(
                (c1 - c0 - beat).abs() <= 0.002,
                "pass {p} at {speed}: {on:?}"
            );
            // The first track click is 0.125 s (song time) after A.
            let d = t0 - 0.125 / speed - c1 - beat;
            assert!(d.abs() <= 0.002, "pass {p} at {speed}: {d} {on:?}");
        }
    }
}

/// M4-17c: a cue is mixed once after the stretcher, before volume and the limiter: the
/// output minus the same chain's output without it is the cue at the volume, behind the
/// limiter's delay, at any speed; a new cue restarts it; mixing allocates nothing.
#[test]
fn a_cue_is_mixed_once_at_the_volume_and_restarts() {
    let cue: Vec<f32> = sine(SR, 0.1, 3000.0, 0.1);
    let (at, n) = (9_600usize, cue.len());
    // Blocks of 512: each cue starts on the first block edge at or after its frame.
    let (s1, s2) = (
        at.div_ceil(BLOCK) * BLOCK,
        (at + n / 2).div_ceil(BLOCK) * BLOCK,
    );
    let run = |with: bool| {
        let s = warmed(RubberBandEngine::R3Short);
        let mut c = Chain::new(VecSource::new(chain_util::tone(2.0)), s);
        c.set_speed(Speed::from_percent(80.0).value);
        c.set_volume_db(-6.0);
        let lat = c.latency_frames();
        let mut cues = [Some(cue.clone().into()), Some(cue.clone().into())];
        let mut old = Vec::with_capacity(2);
        let mut out = vec![0.0f32; 2 * 48_000];
        let (first, rest) = out.split_at_mut(2 * BLOCK);
        lento_testkit::rt::permit_alloc(|| c.process(first));
        assert_no_alloc(|| {
            for (k, buf) in rest.chunks_mut(2 * BLOCK).enumerate() {
                let f = (k + 1) * BLOCK;
                let pcm = match f {
                    _ if !with => None,
                    _ if f == s1 => cues[0].take(),
                    _ if f == s2 => cues[1].take(),
                    _ => None,
                };
                // The second cue cuts the first after half of it.
                old.extend(pcm.and_then(|p| c.play_cue(p)));
                c.process(buf);
            }
        });
        (channel(&out, 2, 0), lat, old.len())
    };
    let ((x, lat, old), (y, _, _)) = (run(true), run(false));
    assert_eq!(old, 1, "the first cue came back to be dropped");
    let g = 10f32.powf(-6.0 / 20.0);
    let mut heard = 0;
    for (i, (p, q)) in x.iter().zip(&y).enumerate() {
        let j = i as i64 - lat as i64;
        let want = match j {
            j if j >= s2 as i64 && j < (s2 + n) as i64 => cue[j as usize - s2],
            j if j >= s1 as i64 && j < s2 as i64 => cue[j as usize - s1],
            _ => 0.0,
        };
        heard += usize::from(want != 0.0);
        assert!(
            (p - q - want * g).abs() < 1e-4,
            "frame {i}: {} vs {}",
            p - q,
            want * g
        );
    }
    assert!(heard > n, "both cues were checked");
}
