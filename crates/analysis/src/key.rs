// SPDX-License-Identifier: GPL-3.0-or-later
//! Global key: tuned chroma from spectral peaks (55 Hz to 2 kHz, about 370 ms frames),
//! correlated with the 24 rotations of the Krumhansl-Kessler probe-tone profiles
//! (Krumhansl, *Cognitive Foundations of Musical Pitch*, 1990).

use crate::stft::{Progress, magnitudes, nearest_pow2};
use crate::{Cancelled, Key, Mode};

const F_LO: f64 = 55.0;
const F_HI: f64 = 2000.0;
/// Krumhansl-Kessler major and minor profiles, tonic first.
const MAJOR: [f64; 12] = [
    6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
];
const MINOR: [f64; 12] = [
    6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
];
/// Correlation margin over the runner-up that counts as full confidence.
const FULL_MARGIN: f64 = 0.15;

/// A spectral peak: fractional MIDI pitch and magnitude.
struct Peak {
    pitch: f64,
    amp: f64,
}

pub(crate) fn detect(
    mono: &[f32],
    rate: u32,
    progress: &mut Progress<'_>,
) -> Result<Option<Key>, Cancelled> {
    let win = nearest_pow2(rate as f64 * 0.37);
    let bin_hz = rate as f64 / win as f64;
    let k_lo = ((F_LO / bin_hz).floor() as usize).max(1);
    let k_hi = ((F_HI / bin_hz).ceil() as usize).min(win / 2 - 1);
    let mut frames: Vec<Vec<Peak>> = Vec::new();
    magnitudes(mono, win, win / 2, progress, |_, m| {
        let top = m[k_lo..=k_hi].iter().fold(0.0f32, |a, &b| a.max(b));
        let floor = (top * 0.01).max(1e-5);
        let mut peaks = Vec::new();
        for k in k_lo..=k_hi {
            let b = m[k];
            if b > floor && b > m[k - 1] && b >= m[k + 1] {
                let (a, c) = (
                    (m[k - 1].max(1e-9) as f64).ln(),
                    (m[k + 1].max(1e-9) as f64).ln(),
                );
                let lb = (b as f64).ln();
                let d = a - 2.0 * lb + c;
                let x = if d.abs() < 1e-12 {
                    0.0
                } else {
                    (0.5 * (a - c) / d).clamp(-0.5, 0.5)
                };
                let f = (k as f64 + x) * bin_hz;
                peaks.push(Peak {
                    pitch: 69.0 + 12.0 * (f / 440.0).log2(),
                    amp: b as f64,
                });
            }
        }
        frames.push(peaks);
    })?;

    // Tuning: circular mean of the peaks' offsets from equal temperament.
    let (mut re, mut im) = (0.0, 0.0);
    for p in frames.iter().flatten() {
        let ph = std::f64::consts::TAU * p.pitch;
        re += p.amp * ph.cos();
        im += p.amp * ph.sin();
    }
    let tuning = im.atan2(re) / std::f64::consts::TAU;

    let mut chroma = [0.0f64; 12];
    let mut used = 0usize;
    for peaks in &frames {
        let mut c = [0.0f64; 12];
        for p in peaks {
            let pc = ((p.pitch - tuning).round() as i64).rem_euclid(12) as usize;
            c[pc] += p.amp;
        }
        let max = c.iter().fold(0.0f64, |a, &b| a.max(b));
        if max > 0.0 {
            used += 1;
            for (s, v) in chroma.iter_mut().zip(c) {
                *s += (1.0 + 10.0 * v / max).ln();
            }
        }
    }
    if used == 0 {
        return Ok(None);
    }
    Ok(best_key(&chroma))
}

fn pearson(a: &[f64; 12], b: &[f64; 12], shift: usize) -> f64 {
    let ma = a.iter().sum::<f64>() / 12.0;
    let mb = b.iter().sum::<f64>() / 12.0;
    let (mut num, mut da, mut db) = (0.0, 0.0, 0.0);
    for i in 0..12 {
        let x = a[(i + shift) % 12] - ma;
        let y = b[i] - mb;
        num += x * y;
        da += x * x;
        db += y * y;
    }
    if da <= 1e-12 || db <= 1e-12 {
        0.0
    } else {
        num / (da * db).sqrt()
    }
}

fn best_key(chroma: &[f64; 12]) -> Option<Key> {
    let mut scores: Vec<(f64, u8, Mode)> = Vec::with_capacity(24);
    for tonic in 0..12u8 {
        scores.push((pearson(chroma, &MAJOR, tonic as usize), tonic, Mode::Major));
        scores.push((pearson(chroma, &MINOR, tonic as usize), tonic, Mode::Minor));
    }
    scores.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (r1, tonic, mode) = scores[0];
    if r1 <= 0.0 {
        return None;
    }
    let margin = ((r1 - scores[1].0) / FULL_MARGIN).clamp(0.0, 1.0);
    Some(Key {
        tonic,
        mode,
        confidence: (r1.clamp(0.0, 1.0) * margin) as f32,
    })
}
