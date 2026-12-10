// SPDX-License-Identifier: GPL-3.0-or-later
//! Offline polyphase windowed-sinc resampler (Blackman window, zero phase). The kernel is 24
//! input taps per side, times `ceil(from / to)` when downsampling so the transition band stays
//! the same width at the output rate; the cutoff is 0.9 of the output Nyquist. Used by the stem model (any source rate), the Opus
//! export (48 kHz, SPEC-EXP-011 AC2) and by MP3 for rates MPEG cannot carry; offline only (allocates).

const BASE_HALF: i64 = 24;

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
    // Cutoff relative to the input Nyquist: 0.9 of the output Nyquist when downsampling.
    let down = from > to;
    let fc = if down {
        0.9 * f64::from(to) / f64::from(from)
    } else {
        0.97
    };
    let half = if down {
        BASE_HALF * i64::from(from.div_ceil(to))
    } else {
        BASE_HALF
    };
    let taps = (2 * half) as usize;
    let mut table = vec![0f32; l as usize * taps];
    for ph in 0..l as usize {
        let frac = ph as f64 / l as f64;
        let row = &mut table[ph * taps..(ph + 1) * taps];
        let mut sum = 0.0;
        let mut vals = vec![0f64; taps];
        for (k, v) in vals.iter_mut().enumerate() {
            let d = (k as i64 - (half - 1)) as f64 - frac; // distance from the output instant
            let a = std::f64::consts::PI * fc * d;
            let sinc = if d == 0.0 { fc } else { fc * a.sin() / a };
            let w = std::f64::consts::PI * (d / half as f64 + 1.0); // 0..2pi across the window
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
                let idx = i + j as i64 - (half - 1);
                if (0..n_in as i64).contains(&idx) {
                    acc += t * x[idx as usize * channels + c];
                }
            }
            out[k as usize * channels + c] = acc;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use lento_testkit::{measure, signal};

    fn tone(from: u32, hz: f64) -> f64 {
        let x = signal::sine(from, 1.0, hz, 0.5);
        let y = resample(&x, 1, from, 48_000);
        assert_eq!(y.len(), 48_000);
        measure::rms_dbfs(&y[4_000..44_000])
    }

    #[test]
    fn downsampling_96k_rejects_30k_and_keeps_15k() {
        let reference = tone(48_000, 15_000.0);
        let pass = tone(96_000, 15_000.0);
        assert!((pass - reference).abs() < 0.5, "{pass} vs {reference}");
        let alias = tone(96_000, 30_000.0);
        assert!(
            alias < pass - 60.0,
            "30 kHz at {alias} dBFS, 15 kHz at {pass}"
        );
    }

    #[test]
    fn high_input_rates_still_reject_aliases() {
        // 192 kHz: 40 kHz would alias to 8 kHz.
        let pass = tone(192_000, 15_000.0);
        assert!(tone(192_000, 40_000.0) < pass - 60.0);
    }
}
