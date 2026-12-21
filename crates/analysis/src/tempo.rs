// SPDX-License-Identifier: GPL-3.0-or-later
//! Global tempo: autocorrelation of the onset envelope weighted by a log-lag prior (Ellis,
//! "Beat Tracking by Dynamic Programming", JNMR 2007), with an octave check that prefers the
//! faster of two candidates an octave apart when its own peak is nearly as strong (the
//! smallest period that explains the pulse; Percival and Tzanetakis 2014 discuss the ratios).

/// Prior centre (BPM) and width (octaves).
const PRIOR_BPM: f64 = 120.0;
const PRIOR_OCTAVES: f64 = 1.4;
/// The faster octave candidate wins when its autocorrelation reaches this share of the best.
const OCTAVE_SHARE: f64 = 0.8;

pub(crate) struct Estimate {
    /// Beat period in frames (fractional).
    pub period: f64,
    /// Normalised autocorrelation at the period, 0..1.
    pub strength: f64,
}

/// Peak of `r` near `i`, refined by a parabola through the three samples around it.
fn refine(r: &[f64], i: usize) -> (f64, f64) {
    if i == 0 || i + 1 >= r.len() {
        return (i as f64, r[i]);
    }
    let (a, b, c) = (r[i - 1], r[i], r[i + 1]);
    let d = a - 2.0 * b + c;
    if d.abs() < 1e-12 {
        return (i as f64, b);
    }
    let x = (0.5 * (a - c) / d).clamp(-0.5, 0.5);
    (i as f64 + x, b - 0.25 * (a - c) * x)
}

pub(crate) fn estimate(env: &[f32], fps: f64, bpm_min: f64, bpm_max: f64) -> Option<Estimate> {
    // Reject a bad range (zero, negative, NaN, inverted) and lags too long for the signal before
    // any usize arithmetic, so a caller's `Config` cannot overflow `3 * hi` or `hi + 1`.
    if !(bpm_min.is_finite() && bpm_max.is_finite() && 0.0 < bpm_min && bpm_min < bpm_max) {
        return None;
    }
    let hi_f = (fps * 60.0 / bpm_min).ceil();
    // Need a few periods of signal.
    if !(hi_f.is_finite() && hi_f * 3.0 <= env.len() as f64) {
        return None;
    }
    let lo = ((fps * 60.0 / bpm_max).floor() as usize).max(2);
    let hi = hi_f as usize;
    let max_lag = hi + 1;
    if lo >= hi {
        return None;
    }
    let mean = env.iter().map(|&v| v as f64).sum::<f64>() / env.len() as f64;
    let x: Vec<f64> = env.iter().map(|&v| v as f64 - mean).collect();
    let n = x.len();
    // Unbiased autocorrelation, normalised by lag 0.
    let mut r = vec![0.0f64; max_lag + 1];
    for (lag, out) in r.iter_mut().enumerate() {
        let s: f64 = x[..n - lag].iter().zip(&x[lag..]).map(|(a, b)| a * b).sum();
        *out = s / (n - lag) as f64;
    }
    if r[0] <= 1e-12 {
        return None;
    }
    let r0 = r[0];
    r.iter_mut().for_each(|v| *v /= r0);

    // Local maxima in range, refined.
    let peaks: Vec<(f64, f64)> = (lo.max(1)..=hi.min(max_lag - 1))
        .filter(|&i| r[i] > 0.0 && r[i] >= r[i - 1] && r[i] >= r[i + 1])
        .map(|i| refine(&r, i))
        .collect();
    let prior = |lag: f64| {
        let bpm = 60.0 * fps / lag;
        (-0.5 * ((bpm / PRIOR_BPM).log2() / PRIOR_OCTAVES).powi(2)).exp()
    };
    let &(mut lag, mut val) = peaks
        .iter()
        .max_by(|a, b| (a.1 * prior(a.0)).total_cmp(&(b.1 * prior(b.0))))?;
    // Octave check: a peak at half the lag, nearly as strong, is the real beat.
    loop {
        let want = lag / 2.0;
        let tol = (want * 0.04).max(1.5);
        match peaks
            .iter()
            .filter(|p| (p.0 - want).abs() <= tol && p.1 >= OCTAVE_SHARE * val)
            .max_by(|a, b| a.1.total_cmp(&b.1))
        {
            Some(&(l, v)) => (lag, val) = (l, v),
            None => break,
        }
    }
    Some(Estimate {
        period: lag,
        strength: val.clamp(0.0, 1.0),
    })
}
