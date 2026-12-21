// SPDX-License-Identifier: GPL-3.0-or-later
//! Degenerate input, cancel, determinism and the speed budget.

use crate::signals::{Rng, chords, click_track, run};
use lento_analysis::{ALGO_VERSION, Cancelled, Config, analyze};

#[test]
fn silence_gives_no_tempo_and_no_key() {
    let a = run(&vec![0.0; 44_100 * 10 * 2], 2, 44_100);
    assert!(a.tempo.is_none());
    assert!(a.beats.is_empty());
    assert!(a.downbeat_s.is_none());
    assert!(a.key.is_none());
    assert_eq!(a.algo_version, ALGO_VERSION);
}

#[test]
fn very_short_and_empty_input_do_not_panic() {
    for n in [0usize, 1, 100, 4_410, 44_100] {
        let pcm: Vec<f32> = (0..n).map(|i| (i as f32 * 0.1).sin() * 0.3).collect();
        let a = run(&pcm, 1, 44_100);
        assert!(a.tempo.is_none_or(|t| t.confidence < 0.5), "{n} samples");
    }
    // Odd channel counts and rates.
    let _ = run(&[0.1; 7], 3, 44_100);
    let _ = run(&[0.1; 100], 0, 44_100);
    let _ = run(&[0.1; 100], 1, 0);
    let _ = run(&click_track(120.0, 5.0, 8_000, 1, None), 1, 8_000);
}

#[test]
fn bad_bpm_range_gives_no_tempo_and_does_not_panic() {
    let pcm = click_track(120.0, 10.0, 44_100, 1, None);
    for (bpm_min, bpm_max) in [
        (0.0, 200.0),
        (-60.0, 200.0),
        (1e-12, 200.0),
        (200.0, 60.0),
        (120.0, 120.0),
        (f64::NAN, 200.0),
        (60.0, f64::INFINITY),
    ] {
        let cfg = Config {
            bpm_min,
            bpm_max,
            ..Config::default()
        };
        let a = analyze(&pcm, 1, 44_100, &cfg, &mut |_| true).unwrap();
        assert!(a.tempo.is_none(), "bpm {bpm_min}..{bpm_max}");
    }
}

#[test]
fn white_noise_has_low_tempo_confidence() {
    let mut rng = Rng(7);
    let pcm: Vec<f32> = (0..44_100 * 15).map(|_| 0.3 * rng.unit()).collect();
    let a = run(&pcm, 1, 44_100);
    eprintln!("noise: tempo {:?}, key {:?}", a.tempo, a.key);
    if let Some(t) = a.tempo {
        assert!(t.confidence < 0.3, "noise confidence {}", t.confidence);
    }
    if let Some(k) = a.key {
        assert!(k.confidence < 0.5, "noise key confidence {}", k.confidence);
    }
}

#[test]
fn progress_returning_false_cancels() {
    let pcm = click_track(120.0, 20.0, 44_100, 2, None);
    for stop_after in [0usize, 3, 20] {
        let mut calls = 0;
        let r = analyze(&pcm, 2, 44_100, &Config::default(), &mut |_| {
            calls += 1;
            calls <= stop_after
        });
        assert_eq!(r, Err(Cancelled), "stop after {stop_after}");
        assert_eq!(calls, stop_after + 1, "stops at the first false");
    }
}

#[test]
fn progress_rises_from_zero_to_one() {
    let pcm = click_track(120.0, 10.0, 44_100, 1, None);
    let mut seen = Vec::new();
    analyze(&pcm, 1, 44_100, &Config::default(), &mut |p| {
        seen.push(p);
        true
    })
    .unwrap();
    assert!(seen.len() >= 3);
    assert!(seen.windows(2).all(|w| w[0] <= w[1]), "monotonic");
    assert_eq!(*seen.last().unwrap(), 1.0);
}

#[test]
fn results_are_deterministic() {
    let mut pcm = click_track(97.0, 15.0, 44_100, 1, Some(4));
    let ch = chords(&[&[48u8, 60, 64, 67][..]; 15], 1.0, 44_100, 0.0);
    for (a, b) in pcm.iter_mut().zip(ch) {
        *a += b;
    }
    assert_eq!(run(&pcm, 1, 44_100), run(&pcm, 1, 44_100));
}

#[test]
fn key_can_be_switched_off() {
    let pcm = chords(&[&[48u8, 60, 64, 67][..]; 8], 1.0, 44_100, 0.0);
    let cfg = Config {
        detect_key: false,
        ..Config::default()
    };
    let a = analyze(&pcm, 1, 44_100, &cfg, &mut |_| true).unwrap();
    assert!(a.key.is_none());
}

/// Speed budget: a 4-minute stereo 44.1 kHz song analyses in under 2 s (release).
#[test]
#[ignore = "timing budget; run with cargo xtask bench-check on a quiet machine"]
fn four_minute_stereo_song_analyses_in_under_2_s() {
    let rate = 44_100;
    let mut pcm = click_track(123.0, 240.0, rate, 2, Some(4));
    let ch = chords(&[&[45, 60, 64, 69], &[50, 62, 65, 69]], 120.0, rate, 0.0);
    for (i, v) in pcm.iter_mut().enumerate() {
        *v += ch[(i / 2).min(ch.len() - 1)];
    }
    let t0 = std::time::Instant::now();
    let a = run(&pcm, 2, rate);
    let s = t0.elapsed().as_secs_f64();
    eprintln!(
        "analysis of 240 s stereo 44.1 kHz: {s:.3} s ({:?} BPM)",
        a.tempo.map(|t| t.bpm)
    );
    assert!(s < 2.0, "took {s} s");
}
