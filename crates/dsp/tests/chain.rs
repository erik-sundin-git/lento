// SPDX-License-Identifier: GPL-3.0-or-later
//! `dsp::Chain` (M1-06): block-size independence, ramps, volume, bypass null, the
//! live-change rules, the swap API, underruns and allocation-free `process`. Playhead
//! alignment across switches is in `tests/switch.rs`.

mod chain_util;

use chain_util::{BLOCK, Fifo, SR, VecSource, cfg, render, run_to, tone, warmed};
use slowdown_dsp::chain::{Chain, SwapError};
use slowdown_dsp::limiter::CLIP_INDICATOR_DB;
use slowdown_dsp::stretch::{RubberBandEngine, StretchConfig, Stretcher};
use slowdown_testkit::rt::{assert_no_alloc, permit_alloc};
use slowdown_testkit::signal::{channel, stereo_pattern};
use slowdown_testkit::{assert_no_clicks, null_test};
use slowdown_types::{Pitch, Quality, Speed};

fn speed(pct: f64) -> Speed {
    Speed::from_percent(pct).value
}

fn pitch(cents: i32) -> Pitch {
    Pitch::from_cents(cents).value
}

/// The output does not depend on the caller's block size (M1-06, SPEC-EXP-001: live and
/// export run the same chain): real engine, speed and pitch changes, a volume ramp, a
/// bypass toggle, a quality swap and a source stall, all at the same output frames.
#[test]
fn output_is_independent_of_block_size() {
    let input = stereo_pattern(SR, 3.0);
    let run = |block: usize| {
        let mut src = VecSource::new(input.clone());
        src.stalls = vec![40, 41];
        let mut chain = Chain::new(src, warmed(RubberBandEngine::R3Finer));
        let mut spare = Some(warmed(RubberBandEngine::R3Short));
        chain.set_speed(speed(70.0));
        chain.set_pitch(pitch(300));
        let mut out = Vec::new();
        for at in [20_000, 30_000, 45_000, 60_000, 100_000] {
            if run_to(&mut chain, &mut out, block, at, |_, _| {}) {
                break;
            }
            match at {
                20_000 => chain.set_volume_db(-12.0),
                30_000 => {
                    chain.set_speed(speed(90.0));
                    chain.set_pitch(pitch(-200));
                }
                45_000 => chain.set_bypass(true),
                60_000 => chain.set_bypass(false),
                _ => {
                    let s = spare.take().expect("spare");
                    assert!(chain.swap_stretcher(s).is_ok());
                }
            }
        }
        run_to(&mut chain, &mut out, block, usize::MAX, |_, _| {});
        out
    };
    let reference = run(BLOCK);
    assert!(reference.len() > 2 * 160_000, "{} samples", reference.len());
    for block in [64, 333, 1000, 4096] {
        let out = run(block);
        assert_eq!(out.len(), reference.len(), "block {block}: length differs");
        let worst = out
            .iter()
            .zip(&reference)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            worst <= 1e-6,
            "block {block}: max difference {worst} (> -120 dB)"
        );
    }
}

/// SPEC-PLAY-050 AC1/AC2, SPEC-DSP-002: volume steps between 0 dB, −40 dB and mute every
/// 30 ms glide without clicks; mute is silent and 0 dB is exact.
#[test]
fn volume_sweeps_do_not_click_and_reach_their_targets() {
    let input = tone(1.0);
    let mut chain = Chain::new(VecSource::new(input.clone()), Fifo::new(true));
    // The last change (at 28 800) is +3 dB, which is clamped to 0 dB.
    let steps = [3.0, -40.0, f32::NEG_INFINITY, -6.0];
    let out = render(&mut chain, 480, usize::MAX, |c, at| {
        if at < 30_000 && at % 1440 == 0 {
            c.set_volume_db(steps[at / 1440 % steps.len()]);
        }
    });
    // Skip the tone's own onset after the limiter delay's silence (testkit follow-up).
    assert_no_clicks(&channel(&out, 2, 0)[1000..], SR);
    assert_eq!(chain.volume_db(), 0.0, "+3 dB is clamped to 0 dB");
    // Once that change has settled, the output equals the input, delayed by the limiter.
    let d = chain.latency_frames();
    for i in 31_000..input.len() / 2 {
        assert_eq!(out[2 * (i + d)], input[2 * i], "frame {i}");
    }
    let mut muted = Chain::new(VecSource::new(input), Fifo::new(true));
    muted.set_volume_db(f32::NEG_INFINITY);
    let out = render(&mut muted, 512, 10_000, |_, _| {});
    assert!(out[2 * 2000..].iter().all(|&x| x == 0.0), "mute is silent");
}

/// SPEC-DSP-002, SPEC-PLAY-020 AC3: speed and pitch swept every block through the real
/// engine produce no clicks.
#[test]
fn speed_and_pitch_sweeps_do_not_click() {
    let mut chain = Chain::new(VecSource::new(tone(3.0)), warmed(RubberBandEngine::R3Short));
    let out = render(&mut chain, 256, usize::MAX, |c, at| {
        let t = at as f64 / f64::from(SR);
        c.set_speed(speed(100.0 - 50.0 * (t * 1.5).sin().abs()));
        c.set_pitch(pitch((200.0 * (t * 2.0).sin()) as i32));
    });
    // Skip the start-up and the abrupt end of the input tone (at 3 s of input, ≥ 3 s out).
    assert_no_clicks(&channel(&out, 2, 0)[4096..3 * SR as usize], SR);
}

/// SPEC-PLAY-041 AC1 / SPEC-PLAY-021 AC1: with bypass on, the output nulls against the
/// input below −90 dBFS whatever speed and pitch are set, and the settings are kept.
#[test]
fn bypass_nulls_against_the_input() {
    let input = stereo_pattern(SR, 2.0);
    let mut chain = Chain::new(
        VecSource::new(input.clone()),
        warmed(RubberBandEngine::R3Finer),
    );
    let (sp, pc) = (speed(50.0), pitch(-700));
    chain.set_speed(sp);
    chain.set_pitch(pc);
    chain.set_bypass(true);
    let out = render(&mut chain, 512, usize::MAX, |_, _| {});
    let d = chain.latency_frames();
    assert_eq!(out.len(), input.len() + 2 * d);
    for ch in 0..2 {
        let n = null_test(&channel(&input, 2, ch), &channel(&out, 2, ch), 4096).expect("null");
        assert_eq!(n.lag, d as isize, "only the limiter's look-ahead delays it");
        assert!(n.residual_dbfs < -90.0, "ch {ch}: {n:?}");
    }
    assert_eq!((chain.speed(), chain.pitch()), (sp, pc));
}

/// SPEC-PLAY-021 AC1: at 100% and 0 c (not bypassed) the output nulls against the input
/// below −90 dBFS after latency alignment, also after leaving and re-entering neutral.
#[test]
fn neutral_settings_null_against_the_input() {
    let input = stereo_pattern(SR, 3.0);
    let mut chain = Chain::new(
        VecSource::new(input.clone()),
        warmed(RubberBandEngine::R3Finer),
    );
    let mut out = render(&mut chain, 512, 48_000, |_, _| {});
    chain.set_speed(speed(80.0));
    run_to(&mut chain, &mut out, 512, 72_000, |_, _| {});
    chain.set_speed(speed(100.0));
    run_to(&mut chain, &mut out, 512, usize::MAX, |_, _| {});
    let d = chain.latency_frames();
    // Compare the first second (never stretched) and the tail after returning to neutral.
    let a = 48_000 - 2_000;
    for ch in 0..2 {
        let (i, o) = (channel(&input, 2, ch), channel(&out, 2, ch));
        let n = null_test(&i[..a], &o[..a + d], 512).expect("null");
        assert_eq!(n.lag, d as isize);
        assert!(n.residual_dbfs < -90.0, "ch {ch} start: {n:?}");
        let tail = &i[i.len() - 48_000..];
        let n = null_test(tail, &o[o.len() - 48_000 - d..], 48_000).expect("null");
        eprintln!(
            "neutral tail ch {ch}: lag {} residual {:.1} dBFS",
            n.lag, n.residual_dbfs
        );
        assert!(n.residual_dbfs < -90.0, "ch {ch} tail: {n:?}");
    }
}

/// SPEC-PLAY-021 AC2: leaving and re-entering the neutral state (speed 100 %, pitch 0)
/// during playback does not click. A tone shows any discontinuity.
#[test]
fn spec_play_021_ac2_toggling_neutral_does_not_click() {
    let mut chain = Chain::new(VecSource::new(tone(5.0)), warmed(RubberBandEngine::R3Finer));
    // Every 0.5 s: out of neutral by speed, back, out by pitch, back, out by both, back.
    let steps: [(f64, i32); 6] = [
        (80.0, 0),
        (100.0, 0),
        (100.0, 150),
        (100.0, 0),
        (125.0, -100),
        (100.0, 0),
    ];
    let out = render(&mut chain, 512, 4 * SR as usize, |c, at| {
        let i = at / (SR as usize / 2);
        if at % (SR as usize / 2) < 512 && (1..=steps.len()).contains(&i) {
            let (s, p) = steps[i - 1];
            c.set_speed(speed(s));
            c.set_pitch(pitch(p));
        }
    });
    assert_eq!(out.len() / 2, 4 * SR as usize);
    assert_no_clicks(&channel(&out, 2, 0)[4096..], SR);
    assert_no_clicks(&channel(&out, 2, 1)[4096..], SR);
}

/// When the engine's live changes are not real-time safe, `process` never calls into it
/// (neither speed nor pitch): the change is stored and reported, and a swapped-in
/// instance carries it.
#[test]
fn unsafe_live_changes_wait_for_a_swap() {
    let mut chain = Chain::new(VecSource::new(tone(1.0)), Fifo::new(false));
    chain.set_speed(speed(50.0));
    chain.set_pitch(pitch(250));
    let _ = render(&mut chain, 512, 4800, |_, _| {});
    let s = chain.stretcher();
    assert_eq!((s.speed_calls, s.pitch_calls), (0, 0));
    assert!(chain.stretch_change_pending());
    let mut next = Fifo::new(false);
    next.set_speed(chain.speed().ratio());
    next.set_pitch_cents(f64::from(chain.pitch().total_cents()));
    assert!(chain.swap_stretcher(next).is_ok());
    let _ = render(&mut chain, 512, 4800, |_, _| {});
    assert!(!chain.stretch_change_pending());
    assert!(chain.take_retired().is_some());
}

/// Review M1-06 #4: a rejected swap never leaves the chain owning nothing: a mismatched
/// instance is retired, and when the retire queue is full the instance is handed back.
#[test]
fn rejected_swaps_retire_or_hand_back_the_instance() {
    let mut chain = Chain::new(VecSource::new(tone(1.0)), Fifo::new(true));
    let mut odd = Fifo::new(true);
    odd.cfg = StretchConfig {
        max_block: 256,
        ..cfg()
    };
    assert!(matches!(
        chain.swap_stretcher(odd),
        Err(SwapError::Mismatch)
    ));
    assert!(
        chain.take_retired().is_some(),
        "the mismatched instance is retired"
    );
    // Four swaps, each replacing the last before it starts: three retired, one pending,
    // leaving one free slot, too few for a fifth (it would retire two).
    for _ in 0..4 {
        assert!(chain.swap_stretcher(Fifo::new(true)).is_ok());
    }
    match chain.swap_stretcher(Fifo::new(true)) {
        Err(SwapError::RetireFull(back)) => drop(back),
        other => panic!("expected RetireFull, got {:?}", other.is_ok()),
    }
    let mut n = 0;
    while chain.take_retired().is_some() {
        n += 1;
    }
    assert_eq!(n, 3);
}

/// A source underrun yields counted silence (one block per stall), then playback
/// resumes; the end is reported.
#[test]
fn source_underrun_and_end_are_reported() {
    let mut src = VecSource::new(tone(0.5));
    src.stalls = vec![3, 4];
    let mut chain = Chain::new(src, Fifo::new(true));
    // Not neutral, so the engine lane plays and is the only reader of the source.
    chain.set_speed(speed(50.0));
    let mut buf = vec![0.0f32; 1024];
    let (mut frames, mut starved) = (0, 0);
    loop {
        let r = chain.process(&mut buf);
        frames += r.frames;
        starved += r.starved;
        if r.ended {
            break;
        }
    }
    assert_eq!(starved, 2 * BLOCK, "one block of silence per stalled read");
    assert_eq!(frames, 24_000 + starved + chain.latency_frames());
}

/// Review M1-06 #5: an engine that reports output but delivers none is an underrun:
/// silence, never stale frames.
#[test]
fn engine_that_delivers_nothing_gives_silence() {
    let mut fifo = Fifo::new(true);
    fifo.stuck = true;
    let mut chain = Chain::new(VecSource::new(tone(0.5)), fifo);
    chain.set_speed(speed(50.0)); // not neutral, so the engine plays
    let mut buf = vec![1.0f32; 2 * 2000];
    let r = chain.process(&mut buf);
    assert_eq!((r.frames, r.starved), (2000, 2000));
    assert!(buf.iter().all(|&x| x == 0.0));
}

/// SPEC-DSP-030 AC1/AC4/AC5/AC6: the chain (live and export alike) ends in the limiter:
/// a source 12 dB over full scale stays under −1 dBFS with the reduction reported, and
/// with the limiter off it is hard-clamped to ±1.0 (SPEC-DSP-031).
#[test]
fn limiter_is_the_last_stage_of_the_chain() {
    let loud: Vec<f32> = tone(1.0).iter().map(|x| x * 8.0).collect();
    let mut chain = Chain::new(VecSource::new(loud.clone()), Fifo::new(true));
    assert!(chain.limiter(), "on by default");
    let mut buf = vec![0.0f32; 2 * 4800];
    chain.process(&mut buf);
    let peak = |x: &[f32]| x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(peak(&buf) <= 10f32.powf(-1.0 / 20.0), "peak {}", peak(&buf));
    assert!(chain.gain_reduction_db() > CLIP_INDICATOR_DB);
    let mut chain = Chain::new(VecSource::new(loud), Fifo::new(true));
    chain.set_limiter(false);
    chain.process(&mut buf);
    assert_eq!(peak(&buf), 1.0);
    assert_eq!(chain.gain_reduction_db(), 0.0);
}

/// One place maps quality modes to engines (M1.md follow-up, SPEC-PLAY-040).
#[test]
fn quality_maps_to_engines() {
    assert_eq!(
        RubberBandEngine::for_quality(Quality::Best),
        RubberBandEngine::R3Finer
    );
    assert_eq!(
        RubberBandEngine::for_quality(Quality::Fast),
        RubberBandEngine::R3Short
    );
}

/// CLAUDE.md rule 3, SPEC-DSP-002 AC2: `process` and every parameter call make no heap
/// operation, at the speed and pitch extremes, across bypass toggles and a stretcher swap.
#[test]
fn process_does_not_allocate() {
    for engine in [RubberBandEngine::R3Finer, RubberBandEngine::R3Short] {
        let mut chain = Chain::new(VecSource::new(tone(4.0)), warmed(engine));
        let mut spare = Some(warmed(engine));
        let mut buf = vec![0.0f32; 2 * 700];
        let extremes = [(20.0, 1250), (200.0, -1250), (20.0, -1250), (200.0, 1250)];
        assert_no_alloc(|| {
            for i in 0..200 {
                if i % 25 == 0 {
                    let (pct, cents) = extremes[(i / 25) % extremes.len()];
                    chain.set_speed(speed(pct));
                    chain.set_pitch(pitch(cents));
                    chain.set_volume_db(-3.0 * (i % 4) as f32);
                }
                if i % 40 == 20 {
                    chain.set_bypass(!chain.bypass());
                }
                if i == 100 {
                    let s = spare.take().expect("spare");
                    assert!(chain.swap_stretcher(s).is_ok());
                }
                chain.process(&mut buf);
            }
        });
        permit_alloc(|| drop(chain.take_retired().expect("swap completed")));
    }
}
