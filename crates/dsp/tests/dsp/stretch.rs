// SPDX-License-Identifier: GPL-3.0-or-later
//! Acceptance tests for `dsp::stretch` (M1-03): pitch, pitch shift and duration.

use crate::chain_util;
use crate::common;

use common::{cents, peak_freq, run_offline, run_realtime, sine};
use lento_dsp::stretch::{ProcessMode, RubberBand, RubberBandEngine, StretchConfig, Stretcher};
use lento_types::Quality;

const SR: u32 = 48_000;
const ENGINES: [RubberBandEngine; 3] = [
    RubberBandEngine::R3Finer,
    RubberBandEngine::R3Short,
    RubberBandEngine::R2Mixed,
];

fn make(engine: RubberBandEngine, mode: ProcessMode) -> RubberBand {
    let cfg = StretchConfig {
        sample_rate: SR,
        channels: 2,
        max_block: common::BLOCK,
        mode,
    };
    RubberBand::new(cfg, engine).expect("rubberband instance")
}

/// Stretch a 440 Hz sine at `speed` with `pitch_cents` and return the measured error in
/// cents against the expected frequency.
fn pitch_error(engine: RubberBandEngine, speed: f64, pitch_cents: f64) -> f64 {
    let mut s = make(engine, ProcessMode::RealTime);
    s.set_speed(speed);
    s.set_pitch_cents(pitch_cents);
    let input = sine(SR, 1.5, 440.0, 2);
    let out = run_realtime(&mut s, &input, speed);
    let expected = 440.0 * 2f64.powf(pitch_cents / 1200.0);
    let err = cents(peak_freq(&out[0], SR, 32_768), expected);
    eprintln!("{engine:?} speed {speed} pitch {pitch_cents}c: {err:+.3} cents");
    err
}

/// SPEC-PLAY-020 AC2 (and the M1-03 sweep): 440 Hz stays 440 Hz ±3 cents at
/// 25/50/75/100/150% speed, for every adapter.
#[test]
fn spec_play_020_pitch_held_across_speeds() {
    for engine in ENGINES {
        for speed in [0.25, 0.5, 0.75, 1.0, 1.5] {
            let err = pitch_error(engine, speed, 0.0);
            assert!(err.abs() <= 3.0, "{engine:?} at {speed}: {err:+.2} cents");
        }
    }
}

/// SPEC-PLAY-030 AC2: +3 st measures 523.25 Hz ±3 cents at 100% and 60% speed.
#[test]
fn spec_play_030_pitch_shift_accuracy() {
    for engine in ENGINES {
        for speed in [1.0, 0.6] {
            let err = pitch_error(engine, speed, 300.0);
            assert!(
                err.abs() <= 3.0,
                "{engine:?} +3 st at {speed}: {err:+.2} cents"
            );
        }
    }
    // Cents are applied too, and downward shifts work (SPEC-PLAY-030 AC1).
    let err = pitch_error(RubberBandEngine::R3Finer, 0.75, -515.0);
    assert!(err.abs() <= 3.0, "-5 st -15 c at 0.75: {err:+.2} cents");
}

/// SPEC-PLAY-020 / SPEC-PLAY-030 AC2: in offline mode the output length is exactly
/// `round(len / speed)` frames, and pitch does not change it.
#[test]
fn spec_play_020_offline_duration_exact() {
    let input = sine(SR, 0.5, 440.0, 2);
    let len = input[0].len();
    for engine in ENGINES {
        for (speed, pitch) in [
            (0.25, 0.0),
            (0.5, 0.0),
            (0.75, 300.0),
            (1.0, 0.0),
            (1.5, -200.0),
        ] {
            let mut s = make(engine, ProcessMode::Offline);
            s.set_speed(speed);
            s.set_pitch_cents(pitch);
            let out = run_offline(&mut s, &input);
            let want = (len as f64 / speed).round() as usize;
            assert_eq!(out[0].len(), want, "{engine:?} speed {speed} pitch {pitch}");
            assert_eq!(out[1].len(), want);
        }
    }
}

/// SPEC-PLAY-040: the three adapters report their fixed latencies (ADR 0001 table (b)), and
/// one place maps quality modes to engines (M1.md follow-up).
#[test]
fn spec_play_040_latency_per_engine() {
    assert_eq!(
        RubberBandEngine::for_quality(Quality::Best),
        RubberBandEngine::R3Finer
    );
    assert_eq!(
        RubberBandEngine::for_quality(Quality::Fast),
        RubberBandEngine::R3Short
    );
    let expect = [
        (RubberBandEngine::R3Finer, 2048),
        (RubberBandEngine::R3Short, 1280),
        (RubberBandEngine::R2Mixed, 1024),
    ];
    for (engine, frames) in expect {
        let s = make(engine, ProcessMode::RealTime);
        let lat = s.latency();
        assert_eq!(
            (lat.start_pad, lat.start_delay),
            (frames, frames),
            "{engine:?}"
        );
    }
}

/// SPEC-PLAY-020 AC1 / SPEC-PLAY-030 AC4: out-of-range values are clamped and the applied
/// value is reported back; non-finite values leave the setting unchanged.
#[test]
fn spec_play_020_clamped_value_reported_back() {
    let mut s = make(RubberBandEngine::R3Short, ProcessMode::RealTime);
    assert_eq!(s.set_speed(0.75), 0.75);
    for (asked, applied) in [(0.0, 0.2), (0.1, 0.2), (3.0, 2.0), (f64::NAN, 2.0)] {
        assert_eq!(s.set_speed(asked), applied, "speed {asked}");
    }
    assert_eq!(s.set_speed(f64::INFINITY), 2.0);
    assert_eq!(s.set_speed(f64::NEG_INFINITY), 2.0);
    assert_eq!(s.speed(), 2.0);
    assert_eq!(s.set_pitch_cents(2000.0), 1250.0);
    assert_eq!(s.set_pitch_cents(-2000.0), -1250.0);
    assert_eq!(s.set_pitch_cents(f64::INFINITY), -1250.0);
    assert_eq!(s.set_pitch_cents(f64::NAN), -1250.0);
    assert_eq!(s.pitch_cents(), -1250.0);
}

/// `configure` keeps speed and pitch: 0.5x and +3 st survive a switch to offline mode.
#[test]
fn configure_keeps_speed_and_pitch() {
    let mut s = make(RubberBandEngine::R3Finer, ProcessMode::RealTime);
    s.set_speed(0.5);
    s.set_pitch_cents(300.0);
    let mut cfg = s.config();
    cfg.mode = ProcessMode::Offline;
    s.configure(cfg).expect("configure");
    assert_eq!((s.speed(), s.pitch_cents()), (0.5, 300.0));
    let input = sine(SR, 1.0, 440.0, 2);
    let out = run_offline(&mut s, &input);
    assert_eq!(out[0].len(), input[0].len() * 2, "still 0.5x");
    let err = cents(peak_freq(&out[0], SR, 32_768), 440.0 * 2f64.powf(0.25));
    assert!(err.abs() <= 3.0, "still +3 st: {err:+.2} cents");
}

/// After the final chunk, further input is refused (0 consumed) without calling the engine,
/// until `reset`. Review finding on M1-03: the engine would drop it and print to stderr.
/// Bad input never panics: wrong channel counts and configs are rejected.
#[test]
fn process_after_final_chunk_is_refused_until_reset() {
    let cfg = StretchConfig {
        sample_rate: SR,
        channels: 0,
        max_block: 512,
        mode: ProcessMode::RealTime,
    };
    assert!(RubberBand::new(cfg, RubberBandEngine::R3Finer).is_err());
    let mut s = make(RubberBandEngine::R3Short, ProcessMode::RealTime);
    let mono = [0.0f32; 64];
    assert_eq!(s.process(&[&mono], false), 0);
    let mut out = [0.0f32; 64];
    assert_eq!(s.retrieve(&mut [&mut out]), 0);

    for engine in [
        RubberBandEngine::R3Finer,
        RubberBandEngine::R3Short,
        RubberBandEngine::R2Mixed,
    ] {
        let mut s = make(engine, ProcessMode::RealTime);
        let block = [0.0f32; 100];
        assert_eq!(s.process(&[&block, &block], true), 100);
        assert_eq!(s.process(&[&block, &block], false), 0, "{engine:?}");
        assert_eq!(s.process(&[&block, &block], true), 0, "{engine:?}");
        s.reset();
        assert_eq!(s.process(&[&block, &block], false), 100, "{engine:?}");
    }
}

/// M2-05b3: re-measures each R3 engine's onset bias (median audible-onset error of 50
/// impulses at varied phases) and checks the table within 1 ms. Slow; run after a Rubber
/// Band update: `cargo test --release -p lento-dsp --test dsp -- stretch:: --ignored --nocapture`.
#[test]
#[ignore]
fn onset_bias_table_matches_the_engines() {
    let pos: Vec<usize> = (0..50).map(|k| 19_000 + k * (14_400 + 101)).collect();
    let mut x = vec![0.0f32; 48_000 * 16];
    for &p in &pos {
        x[p] = 0.8;
    }
    let speeds = [0.2, 0.3, 0.4, 0.5, 0.6, 0.75, 0.9, 1.01, 1.25, 1.5, 2.0];
    for engine in [RubberBandEngine::R3Finer, RubberBandEngine::R3Short] {
        let pitched = [(0.5, 500.0), (0.25, 1200.0), (2.0, -1200.0)];
        for (speed, cents) in speeds.map(|s| (s, 0.0)).into_iter().chain(pitched) {
            let mut s = make(engine, ProcessMode::RealTime);
            s.set_speed(speed);
            s.set_pitch_cents(cents);
            let out = run_realtime(&mut s, &[x.clone(), x.clone()], speed);
            let on = lento_testkit::audible_onsets(&out[0], SR);
            let mut err: Vec<f64> = pos
                .iter()
                .map(|&p| p as f64 / f64::from(SR) / speed)
                .filter_map(|t| on.iter().find(|&&o| (o - t).abs() < 0.06).map(|o| o - t))
                .collect();
            assert!(!err.is_empty(), "{engine:?} at {speed}: no onsets found");
            err.sort_by(f64::total_cmp);
            let (med, table) = (err[err.len() / 2], s.onset_bias());
            println!(
                "{engine:?} {speed} {cents}c: {:+.2} ms, table {:+.2} ms",
                med * 1e3,
                table * 1e3
            );
            assert!((med - table).abs() <= 0.001, "{engine:?} at {speed}");
        }
    }
}

/// Lag in seconds of one impulse at `at` s through the chain (minus its latency) against
/// the offline (studied) engine, at `speed` and `cents`: the best cross-correlation
/// within ±1 ms over 40 ms around the transient.
fn chain_vs_offline(engine: RubberBandEngine, speed: f64, cents: i32, at: f64) -> f64 {
    use lento_testkit::{audible_onsets, signal};
    let mut x = vec![0.0f32; 72_000];
    x[(at * f64::from(SR)) as usize] = 0.8;
    let src = chain_util::VecSource::new(signal::interleave(&[&x, &x]));
    let mut c = lento_dsp::Chain::new(src, chain_util::warmed(engine));
    c.set_speed(lento_types::Speed::from_ratio(speed).value);
    c.set_pitch(lento_types::Pitch::from_cents(cents).value);
    let n = (1.4 / speed * f64::from(SR)) as usize;
    let out = chain_util::render(&mut c, chain_util::BLOCK, n, |_, _| {});
    let live = &signal::channel(&out, 2, 0)[c.latency_frames()..];
    let mut s = make(engine, ProcessMode::Offline);
    s.set_speed(speed);
    s.set_pitch_cents(f64::from(cents));
    let off = &run_offline(&mut s, &[x.clone(), x])[0];
    let on = *audible_onsets(off, SR).first().expect("an onset");
    let from = (on * f64::from(SR)) as usize - 960;
    let corr = |lag: i64| -> f64 {
        (from..from + 1920)
            .map(|i| f64::from(off[i]) * f64::from(live[(i as i64 + lag) as usize]))
            .sum()
    };
    let best = (-48..=48).max_by(|&a, &b| corr(a).total_cmp(&corr(b)));
    best.expect("lags") as f64 / f64::from(SR)
}

/// M2-05b3: the onset bias is the engine's, not the chain's: the chain's stamps (latency
/// included) put a transient where the engine's own offline output has it, ±0.1 ms.
#[test]
fn chain_stamps_match_the_offline_engine() {
    for engine in [RubberBandEngine::R3Finer, RubberBandEngine::R3Short] {
        let lag = chain_vs_offline(engine, 0.5, 0, 0.6007);
        assert!(lag.abs() <= 1e-4, "{engine:?}: {lag}");
    }
}

/// The full sweep of the above (100% at +1 cent, else the chain plays dry).
#[test]
#[ignore]
fn chain_stamps_match_the_offline_engine_sweep() {
    for engine in [RubberBandEngine::R3Finer, RubberBandEngine::R3Short] {
        for (speed, cents) in [(0.5, 0), (1.0, 1), (1.5, 0)] {
            for at in [0.6, 0.6007, 0.6113, 0.7351] {
                let lag = chain_vs_offline(engine, speed, cents, at);
                println!("{engine:?} {speed} {at}: {:+.3} ms", lag * 1e3);
                assert!(lag.abs() <= 1e-4, "{engine:?} {speed} {at}: {lag}");
            }
        }
    }
}
