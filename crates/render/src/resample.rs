// SPDX-License-Identifier: GPL-3.0-or-later
//! Offline polyphase windowed-sinc resampler (Blackman window, 24 taps per side). Only the
//! Opus export needs it (48 kHz, SPEC-EXP-011 AC2); runs on the render thread.

const HALF: i64 = 24;

fn gcd(a: u64, b: u64) -> u64 {
    if b == 0 { a } else { gcd(b, a % b) }
}

/// Convert interleaved `x` from `from` Hz to `to` Hz. Output has `round(frames * to / from)`
/// frames; the signal is zero outside the input.
pub fn resample(x: &[f32], channels: usize, from: u32, to: u32) -> Vec<f32> {
    if from == to || x.is_empty() {
        return x.to_vec();
    }
    let g = gcd(u64::from(from), u64::from(to));
    let (m, l) = (u64::from(from) / g, u64::from(to) / g);
    let n_in = (x.len() / channels) as u64;
    let n_out = (n_in * u64::from(to) + u64::from(from) / 2) / u64::from(from);
    // Cutoff: the lower Nyquist, a little below it.
    let fc = (f64::from(to) / f64::from(from)).min(1.0) * 0.97;
    let taps = (2 * HALF) as usize;
    let mut table = vec![0f32; l as usize * taps];
    for ph in 0..l as usize {
        let frac = ph as f64 / l as f64;
        let row = &mut table[ph * taps..(ph + 1) * taps];
        let mut sum = 0.0;
        let mut vals = vec![0f64; taps];
        for (k, v) in vals.iter_mut().enumerate() {
            let d = (k as i64 - (HALF - 1)) as f64 - frac; // distance from the output instant
            let a = std::f64::consts::PI * fc * d;
            let sinc = if d == 0.0 { fc } else { fc * a.sin() / a };
            let w = std::f64::consts::PI * (d / HALF as f64 + 1.0); // 0..2pi across the window
            let win = 0.42 - 0.5 * w.cos() + 0.08 * (2.0 * w).cos();
            *v = sinc * win;
            sum += *v;
        }
        for (t, v) in row.iter_mut().zip(&vals) {
            *t = (v / sum) as f32;
        }
    }
    let mut out = vec![0f32; n_out as usize * channels];
    for k in 0..n_out {
        let pos = k * m;
        let (i, ph) = ((pos / l) as i64, (pos % l) as usize);
        let row = &table[ph * taps..(ph + 1) * taps];
        for c in 0..channels {
            let mut acc = 0f32;
            for (j, t) in row.iter().enumerate() {
                let idx = i + j as i64 - (HALF - 1);
                if (0..n_in as i64).contains(&idx) {
                    acc += t * x[idx as usize * channels + c];
                }
            }
            out[k as usize * channels + c] = acc;
        }
    }
    out
}
