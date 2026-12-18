// SPDX-License-Identifier: GPL-3.0-or-later
//! Onset strength envelope: log-mel spectral flux with a frequency maximum filter and a
//! two-frame lag (Superflux, Boeck and Widmer, DAFx 2013; mel bands after Ellis 2007).
//! Computed at the file's own rate: the window (about 46 ms) and hop (about 11.6 ms) are
//! chosen in seconds, so the envelope is the same at any rate up to frame quantisation.

use crate::Cancelled;
use crate::stft::{Progress, magnitudes, nearest_pow2};

/// Number of mel bands.
pub(crate) const BANDS: usize = 40;
const F_MIN: f64 = 30.0;
const F_MAX: f64 = 11_000.0;
/// Bands with a centre below this form the low (kick) envelope.
const LOW_HZ: f64 = 200.0;
/// Frames between the compared spectra.
const LAG: usize = 2;

pub(crate) struct Onsets {
    /// Frames per second.
    pub fps: f64,
    /// Onset strength per frame, mean-removed, rectified, unit standard deviation; all zero
    /// when there is no onset at all.
    pub env: Vec<f32>,
    /// The same flux over the bands below 200 Hz, unnormalised.
    pub low: Vec<f32>,
    /// Log-mel spectrum per frame (for beat-synchronous change).
    pub mel: Vec<[f32; BANDS]>,
}

fn hz_to_mel(f: f64) -> f64 {
    2595.0 * (1.0 + f / 700.0).log10()
}

fn mel_to_hz(m: f64) -> f64 {
    700.0 * (10f64.powf(m / 2595.0) - 1.0)
}

/// Triangular mel filters as (first bin, weights); and the centre frequency of each band.
fn filterbank(rate: u32, win: usize) -> (Vec<(usize, Vec<f32>)>, Vec<f64>) {
    let top = F_MAX.min(rate as f64 * 0.45);
    let (m0, m1) = (hz_to_mel(F_MIN), hz_to_mel(top));
    let edges: Vec<f64> = (0..BANDS + 2)
        .map(|i| mel_to_hz(m0 + (m1 - m0) * i as f64 / (BANDS + 1) as f64))
        .collect();
    let bin_hz = rate as f64 / win as f64;
    let mut bank = Vec::with_capacity(BANDS);
    for b in 0..BANDS {
        let (lo, mid, hi) = (edges[b], edges[b + 1], edges[b + 2]);
        let first = (lo / bin_hz).floor() as usize + 1;
        let last = ((hi / bin_hz).ceil() as usize).min(win / 2);
        let mut w: Vec<f32> = (first..last.max(first))
            .map(|k| {
                let f = k as f64 * bin_hz;
                let v = if f <= mid {
                    (f - lo) / (mid - lo)
                } else {
                    (hi - f) / (hi - mid)
                };
                v.max(0.0) as f32
            })
            .collect();
        if w.iter().all(|&v| v == 0.0) {
            // Narrow low bands at short windows: take the nearest bin.
            w = vec![1.0];
            bank.push(((mid / bin_hz).round() as usize, w));
        } else {
            bank.push((first, w));
        }
    }
    (bank, edges[1..=BANDS].to_vec())
}

/// Window and hop (samples) for the onset STFT at `rate`.
pub(crate) fn frame_params(rate: u32) -> (usize, usize) {
    let win = nearest_pow2(rate as f64 * 0.046);
    let hop = ((rate as f64 * 0.0116).round() as usize).max(1);
    (win, hop)
}

pub(crate) fn onsets(
    mono: &[f32],
    rate: u32,
    progress: &mut Progress<'_>,
) -> Result<Onsets, Cancelled> {
    let (win, hop) = frame_params(rate);
    let (bank, centres) = filterbank(rate, win);
    let low_bands = centres.iter().filter(|&&c| c < LOW_HZ).count().max(1);
    let mut mel: Vec<[f32; BANDS]> = Vec::with_capacity(mono.len() / hop + 1);
    magnitudes(mono, win, hop, progress, |_, mags| {
        let mut row = [0.0f32; BANDS];
        for (r, (first, w)) in row.iter_mut().zip(&bank) {
            let e: f32 = w
                .iter()
                .zip(mags.get(*first..).unwrap_or(&[]))
                .map(|(a, b)| a * b)
                .sum();
            *r = (1.0 + 100.0 * e).ln();
        }
        mel.push(row);
    })?;

    let n = mel.len();
    let mut flux = vec![0.0f32; n];
    let mut low = vec![0.0f32; n];
    for t in LAG..n {
        let (cur, prev) = (&mel[t], &mel[t - LAG]);
        let mut sum = 0.0;
        for b in 0..BANDS {
            let r = prev[b.saturating_sub(1)]
                .max(prev[b])
                .max(prev[(b + 1).min(BANDS - 1)]);
            let d = (cur[b] - r).max(0.0);
            sum += d;
            if b < low_bands {
                low[t] += d;
            }
        }
        flux[t] = sum;
    }
    let fps = rate as f64 / hop as f64;
    Ok(Onsets {
        fps,
        env: normalise(&flux, fps),
        low,
        mel,
    })
}

/// Subtracts a 1 s moving mean, half-wave rectifies and scales to unit standard deviation.
fn normalise(flux: &[f32], fps: f64) -> Vec<f32> {
    let n = flux.len();
    let half = (fps * 0.5).round() as usize;
    let mut prefix = vec![0.0f64; n + 1];
    for (i, &v) in flux.iter().enumerate() {
        prefix[i + 1] = prefix[i] + v as f64;
    }
    let mut env: Vec<f32> = (0..n)
        .map(|t| {
            let (a, b) = (t.saturating_sub(half), (t + half + 1).min(n));
            let mean = (prefix[b] - prefix[a]) / (b - a) as f64;
            (flux[t] as f64 - mean).max(0.0) as f32
        })
        .collect();
    let var = env.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / n.max(1) as f64;
    let sd = var.sqrt();
    if sd < 1e-6 {
        env.iter_mut().for_each(|v| *v = 0.0);
    } else {
        env.iter_mut().for_each(|v| *v = (*v as f64 / sd) as f32);
    }
    env
}
