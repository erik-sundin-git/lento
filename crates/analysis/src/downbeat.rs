// SPDX-License-Identifier: GPL-3.0-or-later
//! Downbeat and meter from beat-synchronous features (after Davies and Plumbley, EUSIPCO
//! 2006): per beat, onset strength, low-band (kick) strength and the spectral change from
//! the previous beat. Each bar phase is scored by the mean feature of its beats; the meter
//! (3 or 4) is the one whose best phase stands out more, 4 on a near tie.

use crate::onset::{BANDS, Onsets};

/// Bar phase score contrast that 3/4 must beat 4/4 by (ratio).
const THREE_MARGIN: f64 = 1.05;

/// (index of the first downbeat in `beats`, beats per bar).
pub(crate) fn find(on: &Onsets, beats: &[f64], fixed_meter: Option<u8>) -> (usize, u8) {
    let feat = features(on, beats);
    let score = |m: usize| -> (usize, f64) {
        let mut sums = vec![(0.0f64, 0usize); m];
        for (i, &f) in feat.iter().enumerate() {
            sums[i % m].0 += f;
            sums[i % m].1 += 1;
        }
        let means: Vec<f64> = sums
            .iter()
            .map(|&(s, c)| if c > 0 { s / c as f64 } else { 0.0 })
            .collect();
        let avg = means.iter().sum::<f64>() / m as f64;
        let (best, &top) = means
            .iter()
            .enumerate()
            .fold((0, &f64::MIN), |acc, x| if *x.1 > *acc.1 { x } else { acc });
        (best, if avg > 0.0 { top / avg } else { 1.0 })
    };
    let meter = match fixed_meter {
        Some(m) => m.max(1),
        None if beats.len() >= 12 => {
            let (c3, c4) = (score(3).1, score(4).1);
            if c3 > c4 * THREE_MARGIN && c3 > THREE_MARGIN {
                3
            } else {
                4
            }
        }
        None => 4,
    };
    if beats.len() < 2 * meter as usize {
        return (0, meter);
    }
    (score(meter as usize).0, meter)
}

/// One feature value per beat, each part scaled to mean 1 over the song.
fn features(on: &Onsets, beats: &[f64]) -> Vec<f64> {
    let n = on.env.len();
    let r = (0.03 * on.fps).round().max(1.0) as usize;
    let around = |v: &[f32], b: f64| -> f64 {
        let t = (b.round() as usize).min(n.saturating_sub(1));
        let (a, z) = (t.saturating_sub(r), (t + r + 1).min(n));
        v[a..z].iter().fold(0.0f32, |m, &x| m.max(x)) as f64
    };
    let strength: Vec<f64> = beats.iter().map(|&b| around(&on.env, b)).collect();
    let low: Vec<f64> = beats.iter().map(|&b| around(&on.low, b)).collect();
    // Mean log-mel spectrum of each beat segment, and its change from the previous one.
    let seg_mean = |a: f64, b: f64| -> [f32; BANDS] {
        let (a, b) = (a.round() as usize, (b.round() as usize).min(n));
        let mut m = [0.0f32; BANDS];
        if b > a {
            for row in &on.mel[a..b] {
                m.iter_mut().zip(row).for_each(|(x, y)| *x += y);
            }
            m.iter_mut().for_each(|x| *x /= (b - a) as f32);
        }
        m
    };
    let segs: Vec<[f32; BANDS]> = (0..beats.len())
        .map(|i| {
            let end = beats.get(i + 1).copied().unwrap_or(n as f64);
            seg_mean(beats[i], end)
        })
        .collect();
    let change: Vec<f64> = (0..beats.len())
        .map(|i| {
            if i == 0 {
                return 0.0;
            }
            segs[i]
                .iter()
                .zip(&segs[i - 1])
                .map(|(a, b)| ((a - b) as f64).powi(2))
                .sum::<f64>()
                .sqrt()
        })
        .collect();
    let unit = |v: &[f64]| -> Vec<f64> {
        let m = v.iter().sum::<f64>() / v.len().max(1) as f64;
        v.iter()
            .map(|&x| if m > 1e-9 { x / m } else { 0.0 })
            .collect()
    };
    let (s, l, c) = (unit(&strength), unit(&low), unit(&change));
    (0..beats.len()).map(|i| s[i] + l[i] + 0.5 * c[i]).collect()
}
