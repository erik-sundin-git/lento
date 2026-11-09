// SPDX-License-Identifier: GPL-3.0-or-later
//! Pitch, level, duration and null-test measurements on mono `f32` signals.
//!
//! Use [`crate::signal::channel`] to pull one channel out of an interleaved buffer.

use realfft::RealFftPlanner;
use realfft::num_complex::Complex;
use std::f64::consts::TAU;

/// Largest analysis window [`pitch_hz`] uses, in frames.
const MAX_PITCH_WINDOW: usize = 65_536;

/// Interval from `reference` to `freq` in cents (positive when `freq` is higher).
pub fn cents(freq: f64, reference: f64) -> f64 {
    1200.0 * (freq / reference).log2()
}

/// Frequency in Hz of the strongest spectral peak above 20 Hz.
///
/// Analyses the centre of `x` (up to 65 536 frames) with a Hann window, zero-padded
/// to at least 4× its length, and refines the peak by parabolic interpolation of the
/// log magnitude. On a clean sine of at least 0.2 s the error is under 0.1 cent;
/// shorter signals work but are less accurate.
///
/// It measures **one** tone: with several partials it returns the loudest, and a
/// chord or noise gives a meaningless answer. Measure windows of a sweep separately.
///
/// # Panics
/// If `x` is shorter than 1024 frames.
pub fn pitch_hz(x: &[f32], sr: u32) -> f64 {
    assert!(x.len() >= 1024, "pitch_hz needs at least 1024 frames");
    let n = x.len().min(MAX_PITCH_WINDOW);
    let start = (x.len() - n) / 2;
    let n_fft = (4 * n).next_power_of_two();
    let mut buf = vec![0.0f64; n_fft];
    for (i, (b, &v)) in buf.iter_mut().zip(&x[start..start + n]).enumerate() {
        *b = f64::from(v) * (0.5 - 0.5 * (TAU * i as f64 / n as f64).cos());
    }
    let fft = RealFftPlanner::<f64>::new().plan_fft_forward(n_fft);
    let mut spec = fft.make_output_vec();
    fft.process(&mut buf, &mut spec)
        .expect("buffer sizes come from the planner");
    let mag: Vec<f64> = spec.iter().map(|c| c.norm().max(1e-300).ln()).collect();
    let lo = ((20.0 * n_fft as f64 / f64::from(sr)) as usize).max(1);
    let k = (lo..mag.len() - 1)
        .max_by(|&a, &b| mag[a].total_cmp(&mag[b]))
        .unwrap_or(lo);
    let (a, b, c) = (mag[k - 1], mag[k], mag[k + 1]);
    let d = 0.5 * (a - c) / (a - 2.0 * b + c);
    (k as f64 + d) * f64::from(sr) / n_fft as f64
}

/// Pitch of `x` (see [`pitch_hz`]) in cents relative to `reference_hz`.
pub fn pitch_cents(x: &[f32], sr: u32, reference_hz: f64) -> f64 {
    cents(pitch_hz(x, sr), reference_hz)
}

/// RMS level of `x` in dBFS (a full-scale sine is −3.01 dBFS). Silence gives −240.
pub fn rms_dbfs(x: &[f32]) -> f64 {
    let sum: f64 = x.iter().map(|&v| f64::from(v).powi(2)).sum();
    to_db((sum / x.len().max(1) as f64).sqrt())
}

fn to_db(amplitude: f64) -> f64 {
    20.0 * amplitude.max(1e-12).log10()
}

/// Expected output length of an offline stretch: `round(input_frames / speed)` (ADR 0001).
pub fn stretched_frames(input_frames: usize, speed: f64) -> usize {
    (input_frames as f64 / speed).round() as usize
}

/// Assert that `actual` frames is within `tolerance` frames of `expected`.
///
/// # Panics
/// With both lengths, the difference and the difference in ms at `sr`.
#[track_caller]
pub fn assert_duration(actual: usize, expected: usize, tolerance: usize, sr: u32) {
    let diff = actual as i64 - expected as i64;
    assert!(
        diff.unsigned_abs() <= tolerance as u64,
        "duration {actual} frames, expected {expected} ± {tolerance} \
         (off by {diff} frames = {:.3} ms)",
        diff as f64 * 1000.0 / f64::from(sr)
    );
}

/// Result of [`null_test`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NullTest {
    /// Frames by which `actual` lags `reference`: `actual[i + lag] ≈ reference[i]`.
    pub lag: isize,
    /// Normalised cross-correlation at `lag`, −1..=1. Near −1 means `actual` is inverted.
    pub correlation: f64,
    /// Frames compared after alignment.
    pub overlap: usize,
    /// RMS of `actual − reference` over the overlap, in dBFS.
    pub residual_dbfs: f64,
    /// The same residual relative to the reference's RMS over the overlap, in dB
    /// (0 dB: the residual is as loud as the reference, e.g. `actual` is silent).
    pub residual_db: f64,
}

/// Latency-aligned null test.
///
/// Finds the lag in `-max_lag..=max_lag` with the largest absolute cross-correlation,
/// then reports the residual of `actual − reference` over the overlap. It does not
/// compensate gain or polarity: an inverted `actual` shows `correlation ≈ −1` and a
/// +6 dB residual. Check lengths separately with [`assert_duration`].
///
/// Use a broadband reference (chirp, clicks, [`crate::signal::stereo_pattern`], music):
/// a pure tone correlates equally well a whole period off, so its lag is ambiguous.
///
/// # Errors
/// If either signal is empty, the reference is silent over the overlap, or the overlap
/// is under 90% of the longer signal (e.g. `actual` is truncated or mostly missing).
pub fn null_test(reference: &[f32], actual: &[f32], max_lag: usize) -> Result<NullTest, String> {
    if reference.is_empty() || actual.is_empty() {
        return Err(format!(
            "null test on an empty signal (reference {} frames, actual {})",
            reference.len(),
            actual.len()
        ));
    }
    let lag = best_lag(reference, actual, max_lag);
    let (mut diff, mut rr, mut aa, mut ra, mut overlap) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0);
    for (i, &r) in reference.iter().enumerate() {
        let j = i as isize + lag;
        if let Some(&a) = usize::try_from(j).ok().and_then(|j| actual.get(j)) {
            let (r, a) = (f64::from(r), f64::from(a));
            diff += (a - r).powi(2);
            rr += r * r;
            aa += a * a;
            ra += r * a;
            overlap += 1;
        }
    }
    // Coverage is judged against the reference only: extra or missing frames caused by
    // latency are legitimate here; check output length separately with `assert_duration`.
    if overlap * 10 < reference.len() * 9 {
        return Err(format!(
            "null test overlap is {overlap} frames at lag {lag}, under 90% of the {}-frame reference",
            reference.len()
        ));
    }
    if rr == 0.0 {
        return Err("null test reference is silent over the overlap".into());
    }
    Ok(NullTest {
        lag,
        correlation: ra / (rr * aa).sqrt().max(1e-300),
        overlap,
        residual_dbfs: to_db((diff / overlap as f64).sqrt()),
        residual_db: 10.0 * (diff / rr).max(1e-24).log10(),
    })
}

/// Lag maximising `|sum_i reference[i] * actual[i + lag]|`, by FFT cross-correlation.
fn best_lag(reference: &[f32], actual: &[f32], max_lag: usize) -> isize {
    let n_fft = (reference.len() + actual.len()).next_power_of_two().max(2);
    let mut planner = RealFftPlanner::<f64>::new();
    let fwd = planner.plan_fft_forward(n_fft);
    let spectrum = |x: &[f32]| {
        let mut buf = vec![0.0f64; n_fft];
        for (b, &v) in buf.iter_mut().zip(x) {
            *b = f64::from(v);
        }
        let mut s = fwd.make_output_vec();
        fwd.process(&mut buf, &mut s)
            .expect("buffer sizes come from the planner");
        s
    };
    let (r, a) = (spectrum(reference), spectrum(actual));
    let mut cross: Vec<Complex<f64>> = r.iter().zip(&a).map(|(r, a)| r.conj() * a).collect();
    // DC and Nyquist bins must be purely real for the inverse real FFT.
    let last = cross.len() - 1;
    cross[0].im = 0.0;
    cross[last].im = 0.0;
    let inv = planner.plan_fft_inverse(n_fft);
    let mut corr = inv.make_output_vec();
    inv.process(&mut cross, &mut corr)
        .expect("buffer sizes come from the planner");
    let max_lag = max_lag.min(n_fft / 2 - 1) as isize;
    (-max_lag..=max_lag)
        .max_by(|&p, &q| {
            let at = |l: isize| corr[l.rem_euclid(n_fft as isize) as usize];
            at(p).abs().total_cmp(&at(q).abs())
        })
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::{log_chirp, sine};

    #[test]
    fn sine_pitch_within_a_tenth_of_a_cent() {
        for sr in [44_100, 48_000, 96_000] {
            for f in [55.0, 220.0, 440.0, 1000.3, 3000.0, 7919.0] {
                let c = pitch_cents(&sine(sr, 0.2, f, 0.5), sr, f);
                assert!(c.abs() < 0.1, "{f} Hz @ {sr}: {c} cents");
            }
        }
    }

    #[test]
    fn detects_a_semitone_shift() {
        let f = 440.0 * 2f64.powf(1.0 / 12.0);
        let c = pitch_cents(&sine(48_000, 0.5, f, 0.5), 48_000, 440.0);
        assert!((c - 100.0).abs() < 0.1, "{c}");
    }

    #[test]
    fn rms_of_full_scale_sine() {
        assert!((rms_dbfs(&sine(48_000, 1.0, 1000.0, 1.0)) + 3.0103).abs() < 0.001);
        assert_eq!(rms_dbfs(&[0.0; 16]), -240.0);
    }

    #[test]
    fn duration_helpers() {
        assert_eq!(stretched_frames(441_000, 0.7), 630_000);
        assert_duration(1001, 1000, 1, 48_000);
    }

    #[test]
    #[should_panic(expected = "off by 3 frames")]
    fn duration_out_of_tolerance_panics() {
        assert_duration(1003, 1000, 1, 48_000);
    }

    #[test]
    fn null_test_finds_latency_and_nulls() {
        let x = log_chirp(48_000, 1.0, 100.0, 8000.0, 0.5);
        for delay in [0usize, 1, 1280, 2048] {
            let mut y = vec![0.0; delay];
            y.extend_from_slice(&x);
            let t = null_test(&x, &y, 4096).expect("valid");
            assert_eq!(t.lag, delay as isize);
            assert!(t.residual_dbfs < -200.0, "{t:?}");
        }
        let early = null_test(&x[100..], &x, 4096).expect("valid");
        assert_eq!(early.lag, 100);
    }

    #[test]
    fn null_test_reports_the_residual_level() {
        let x = sine(48_000, 1.0, 440.0, 0.5);
        let y: Vec<f32> = x.iter().map(|v| v * 0.9).collect();
        // Residual is a 0.05-amplitude sine: 20 log10(0.05 / sqrt 2) = -29.03 dBFS.
        let t = null_test(&x, &y, 64).expect("valid");
        assert_eq!(t.lag, 0);
        assert!((t.residual_dbfs + 29.03).abs() < 0.01, "{t:?}");
        assert!((t.residual_db + 20.0).abs() < 0.01, "{t:?}");
    }

    /// Review regression: empty or truncated output must not null.
    #[test]
    fn null_test_rejects_empty_and_truncated_output() {
        let x = log_chirp(48_000, 1.0, 100.0, 8000.0, 0.5);
        assert!(null_test(&x, &[], 64).is_err());
        assert!(null_test(&x, &x[..4800], 64).is_err());
        assert!(null_test(&[0.0; 4800], &x[..4800], 64).is_err());
    }

    /// Review round 2 regression: a latency-shifted but otherwise identical output is a valid
    /// comparison, whether it is the reference plus latency or a same-length capture.
    #[test]
    fn null_test_accepts_latency_shifted_output() {
        let x = log_chirp(48_000, 1.0, 100.0, 8000.0, 0.5);
        let latency = 6000;
        let mut delayed = vec![0.0f32; latency];
        delayed.extend_from_slice(&x);
        let t = null_test(&x, &delayed, 8192).expect("ref + latency is valid");
        assert_eq!(t.lag, latency as isize);
        assert!(t.residual_db < -100.0, "{t:?}");
        let capture = &delayed[..x.len()];
        let t = null_test(&x[..x.len() - latency], capture, 8192).expect("same-length capture");
        assert_eq!(t.lag, latency as isize);
    }

    /// Review regression: silence against a quiet reference is a 0 dB residual, not a pass.
    #[test]
    fn silent_output_against_a_quiet_reference_fails_relative() {
        let x = log_chirp(48_000, 1.0, 100.0, 8000.0, 0.001);
        let t = null_test(&x, &vec![0.0; x.len()], 64).expect("valid");
        assert!(t.residual_db.abs() < 0.01, "{t:?}");
    }

    /// Review regression: an inverted tone aligns at lag 0 and reports the inversion.
    #[test]
    fn inverted_output_is_reported() {
        let x = sine(48_000, 1.0, 440.0, 0.5);
        let y: Vec<f32> = x.iter().map(|v| -v).collect();
        let t = null_test(&x, &y, 256).expect("valid");
        assert_eq!(t.lag, 0, "{t:?}");
        assert!((t.correlation + 1.0).abs() < 1e-9, "{t:?}");
        assert!((t.residual_db - 6.02).abs() < 0.01, "{t:?}");
    }
}
