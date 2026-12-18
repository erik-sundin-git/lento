// SPDX-License-Identifier: GPL-3.0-or-later
//! Beat tracking by dynamic programming (Ellis, JNMR 2007): each beat adds its onset strength
//! and pays `tightness * ln(gap / period)^2` for deviating from the global period. Beats are
//! then trimmed at silent ends, snapped to the local envelope peak, and a constant-tempo line
//! is fitted by least squares (the session grid is constant BPM plus an anchor).

/// Weight of the tempo-deviation cost against onset strength (envelope has unit RMS).
const TIGHTNESS: f64 = 100.0;
/// Snap window around each beat, seconds.
const SNAP_S: f64 = 0.02;

/// Beat positions in fractional frames.
pub(crate) fn track(env: &[f32], period: f64, fps: f64) -> Vec<f64> {
    let n = env.len();
    if n == 0 || period < 2.0 {
        return Vec::new();
    }
    let (min_gap, max_gap) = (
        (period / 2.0).round().max(1.0) as usize,
        (period * 2.0).round() as usize,
    );
    let penalty: Vec<f64> = (0..=max_gap)
        .map(|g| {
            if g < min_gap {
                f64::INFINITY
            } else {
                TIGHTNESS * (g as f64 / period).ln().powi(2)
            }
        })
        .collect();
    let mut score = vec![0.0f64; n];
    let mut back = vec![usize::MAX; n];
    for t in 0..n {
        let mut best = 0.0;
        let mut arg = usize::MAX;
        for g in min_gap..=max_gap.min(t) {
            let v = score[t - g] - penalty[g];
            if v > best {
                best = v;
                arg = t - g;
            }
        }
        score[t] = env[t] as f64 + best;
        back[t] = arg;
    }
    // End on the best score within the last period.
    let tail = n.saturating_sub(period.ceil() as usize);
    let mut t = (tail..n)
        .max_by(|&a, &b| score[a].total_cmp(&score[b]))
        .unwrap_or(0);
    let mut beats = vec![t];
    while back[t] != usize::MAX {
        t = back[t];
        beats.push(t);
    }
    beats.reverse();
    trim_and_snap(env, &beats, snap_frames(fps))
}

/// Strongest envelope value within `r` frames of `t`, and its frame.
fn local_peak(env: &[f32], t: usize, r: usize) -> (usize, f32) {
    let (a, b) = (t.saturating_sub(r), (t + r + 1).min(env.len()));
    (a..b).fold(
        (t, env[t]),
        |acc, i| if env[i] > acc.1 { (i, env[i]) } else { acc },
    )
}

fn trim_and_snap(env: &[f32], beats: &[usize], r: usize) -> Vec<f64> {
    let strength: Vec<f32> = beats.iter().map(|&b| local_peak(env, b, r).1).collect();
    let rms = (strength.iter().map(|&s| (s as f64).powi(2)).sum::<f64>()
        / strength.len().max(1) as f64)
        .sqrt();
    let keep = |i: &usize| strength[*i] as f64 >= 0.5 * rms && rms > 0.0;
    let Some(first) = (0..beats.len()).find(keep) else {
        return Vec::new();
    };
    let last = (0..beats.len()).rev().find(keep).unwrap_or(first);
    beats[first..=last]
        .iter()
        .map(|&b| {
            let (p, v) = local_peak(env, b, r);
            if v <= 0.0 || p == 0 || p + 1 >= env.len() {
                return b as f64;
            }
            let (a, c) = (env[p - 1] as f64, env[p + 1] as f64);
            let d = a - 2.0 * v as f64 + c;
            let x = if d.abs() < 1e-12 {
                0.0
            } else {
                (0.5 * (a - c) / d).clamp(-0.5, 0.5)
            };
            p as f64 + x
        })
        .collect()
}

/// Snap window in frames for `fps`.
fn snap_frames(fps: f64) -> usize {
    (SNAP_S * fps).round().max(1.0) as usize
}

/// Least-squares constant-tempo line through beat times: (period seconds, time of the first
/// beat on the line, RMS residual seconds).
pub(crate) fn fit_line(times: &[f64], period: f64) -> Option<(f64, f64, f64)> {
    if times.len() < 2 {
        return None;
    }
    let mut p = period;
    let mut fit = (p, times[0], 0.0);
    for _ in 0..2 {
        let k: Vec<f64> = times
            .iter()
            .map(|&t| ((t - times[0]) / p).round())
            .collect();
        let n = times.len() as f64;
        let (mk, mt) = (k.iter().sum::<f64>() / n, times.iter().sum::<f64>() / n);
        let var: f64 = k.iter().map(|&x| (x - mk).powi(2)).sum();
        if var <= 0.0 {
            return None;
        }
        let cov: f64 = k
            .iter()
            .zip(times)
            .map(|(&x, &t)| (x - mk) * (t - mt))
            .sum();
        p = cov / var;
        let a = mt - p * mk;
        let res = (k
            .iter()
            .zip(times)
            .map(|(&x, &t)| (t - a - p * x).powi(2))
            .sum::<f64>()
            / n)
            .sqrt();
        fit = (p, a, res);
    }
    (fit.0 > 0.0).then_some(fit)
}
