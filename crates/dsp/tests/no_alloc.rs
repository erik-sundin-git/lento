// SPDX-License-Identifier: GPL-3.0-or-later
//! CLAUDE.md rule 3 / ADR 0001 §4: after `warm_up`, `process`/`retrieve` make no allocations.
//!
//! Heap operations are counted by `slowdown_testkit::rt`, which interposes the C `malloc`
//! family, so the C++ `new` inside librubberband is seen as well as Rust allocations.
//! Counting is per thread, so the test harness does not interfere.

mod common;

use common::{BLOCK, sine};
use slowdown_dsp::stretch::{
    ProcessMode, RubberBand, RubberBandEngine, StretchConfig, Stretcher, warm_up,
};
use slowdown_testkit::rt::count_allocs as count;

fn cfg() -> StretchConfig {
    StretchConfig {
        sample_rate: 48_000,
        channels: 2,
        max_block: BLOCK,
        mode: ProcessMode::RealTime,
    }
}

/// The DSP-thread loop: pad, then process/retrieve in max-size blocks, applying
/// `params(block)` before each `process()`. Everything is preallocated by the caller.
fn rt_loop(
    s: &mut RubberBand,
    input: &[Vec<f32>],
    out: &mut [Vec<f32>; 2],
    params: impl Fn(usize) -> Option<(f64, f64)>,
) -> usize {
    let zeros = [0.0f32; BLOCK];
    let mut produced = 0;
    let mut pull = |s: &mut RubberBand| {
        while s.available().is_some_and(|a| a > 0) {
            let [l, r] = &mut *out;
            produced += s.retrieve(&mut [l.as_mut_slice(), r.as_mut_slice()]);
        }
    };
    let mut pad = s.latency().start_pad;
    while pad > 0 {
        let z = &zeros[..pad.min(BLOCK)];
        pad -= s.process(&[z, z], false);
        pull(s);
    }
    for (i, pos) in (0..input[0].len() - BLOCK).step_by(BLOCK).enumerate() {
        if let Some((speed, cents)) = params(i) {
            s.set_speed(speed);
            s.set_pitch_cents(cents);
        }
        s.process(
            &[&input[0][pos..pos + BLOCK], &input[1][pos..pos + BLOCK]],
            false,
        );
        pull(s);
    }
    produced
}

/// CLAUDE.md rule 3 / ADR 0001 §4 (SPEC-PLAY-040: swap in pre-warmed instances): zero
/// heap operations on the real-time path after a default (1.0x) `warm_up`, for all three
/// adapters. Engines with `live_changes_rt_safe` change speed and pitch live, including the
/// extremes 0.2x/+1250 c and 2.0x/-1250 c.
#[test]
fn no_alloc_in_process_after_warm_up() {
    let input = sine(48_000, 2.0, 440.0, 2);
    let mut out = [vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]];
    for engine in [
        RubberBandEngine::R3Finer,
        RubberBandEngine::R3Short,
        RubberBandEngine::R2Mixed,
    ] {
        let (s, a_new) = count(|| RubberBand::new(cfg(), engine).expect("instance"));
        assert!(a_new > 0, "malloc hook is not active (counted {a_new})");
        let mut s = s;
        warm_up(&mut s);
        let live = s.live_changes_rt_safe();
        assert_eq!(live, engine != RubberBandEngine::R2Mixed);
        let steps = [
            (0.2, 1250.0),
            (2.0, -1250.0),
            (0.2, 0.0),
            (2.0, 0.0),
            (0.5, -300.0),
            (1.5, 300.0),
        ];
        let (produced, ops) = count(|| {
            rt_loop(&mut s, &input, &mut out, |i| {
                (live && i % 30 == 0).then(|| steps[(i / 30) % steps.len()])
            })
        });
        eprintln!("{engine:?}: {produced} frames, {ops} heap operations after warm-up");
        assert!(
            produced > 48_000,
            "{engine:?} produced only {produced} frames"
        );
        assert_eq!(ops, 0, "{engine:?} touched the heap on the RT path");
    }
}

/// Regression (review of M1-03): a block longer than `max_block` is truncated to
/// `max_block` in one engine call, so the engine never grows its output buffer.
#[test]
fn oversized_block_is_truncated_without_allocating() {
    let long = vec![0.25f32; 16_384];
    for engine in [RubberBandEngine::R3Finer, RubberBandEngine::R3Short] {
        let mut s = RubberBand::new(cfg(), engine).expect("instance");
        s.set_speed(0.2);
        warm_up(&mut s);
        let (used, ops) = count(|| s.process(&[&long, &long], true));
        assert_eq!(used, BLOCK, "{engine:?} consumed {used} frames");
        assert_eq!(ops, 0, "{engine:?} touched the heap on an oversized block");
        assert_ne!(
            s.available(),
            None,
            "`last` must not apply to a truncated block"
        );
    }
}

/// The hook sees allocations inside `process`: a fresh R3 instance without `warm_up`
/// allocates on its first calls (ADR 0001 §4), which is why `warm_up` exists.
#[test]
fn fresh_r3_allocates_without_warm_up() {
    let mut s = RubberBand::new(cfg(), RubberBandEngine::R3Short).expect("instance");
    let input = sine(48_000, 0.5, 440.0, 2);
    let mut out = [vec![0.0f32; BLOCK], vec![0.0f32; BLOCK]];
    let (_, ops) = count(|| rt_loop(&mut s, &input, &mut out, |_| None));
    assert!(ops > 0, "expected lazy allocations, counted {ops}");
}
