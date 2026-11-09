// SPDX-License-Identifier: GPL-3.0-or-later
//! Minimal private test helpers for the stretcher tests.
// TODO(M1-02): switch to testkit (signal generators, pitch assertion, assert_no_alloc).
#![allow(dead_code)]

use rustfft::{FftPlanner, num_complex::Complex};
use slowdown_dsp::stretch::Stretcher;
use std::f64::consts::PI;

/// Block size used to drive the stretchers, like the planned DSP thread.
pub const BLOCK: usize = 512;

/// A sine of `freq` Hz at amplitude 0.5, `secs` long, duplicated on `channels` channels.
pub fn sine(sr: u32, secs: f64, freq: f64, channels: usize) -> Vec<Vec<f32>> {
    let n = (secs * f64::from(sr)) as usize;
    let x: Vec<f32> = (0..n)
        .map(|i| (0.5 * (2.0 * PI * freq * i as f64 / f64::from(sr)).sin()) as f32)
        .collect();
    vec![x; channels]
}

/// Peak frequency of the middle `n_fft` frames: Hann window, parabolic interpolation on
/// the log magnitude.
pub fn peak_freq(x: &[f32], sr: u32, n_fft: usize) -> f64 {
    assert!(x.len() >= n_fft, "signal too short for the FFT");
    let start = (x.len() - n_fft) / 2;
    let mut buf: Vec<Complex<f64>> = (0..n_fft)
        .map(|i| {
            let w = 0.5 - 0.5 * (2.0 * PI * i as f64 / n_fft as f64).cos();
            Complex::new(f64::from(x[start + i]) * w, 0.0)
        })
        .collect();
    FftPlanner::new().plan_fft_forward(n_fft).process(&mut buf);
    let mag: Vec<f64> = buf[..n_fft / 2]
        .iter()
        .map(|c| c.norm().max(1e-30).ln())
        .collect();
    let k = (2..mag.len() - 1)
        .max_by(|&a, &b| mag[a].total_cmp(&mag[b]))
        .expect("non-empty spectrum");
    let (a, b, c) = (mag[k - 1], mag[k], mag[k + 1]);
    let d = 0.5 * (a - c) / (a - 2.0 * b + c);
    (k as f64 + d) * f64::from(sr) / n_fft as f64
}

/// Distance from `f` to `reference` in cents.
pub fn cents(f: f64, reference: f64) -> f64 {
    1200.0 * (f / reference).log2()
}

/// Pull everything that is ready out of `s` and append it to `out`.
fn drain(s: &mut dyn Stretcher, out: &mut [Vec<f32>], tmp: &mut [Vec<f32>]) {
    while let Some(a) = s.available() {
        if a == 0 {
            return;
        }
        let n = a.min(BLOCK);
        let mut o: Vec<&mut [f32]> = tmp.iter_mut().map(|t| &mut t[..n]).collect();
        let got = s.retrieve(&mut o);
        for (dst, t) in out.iter_mut().zip(tmp.iter()) {
            dst.extend_from_slice(&t[..got]);
        }
    }
}

/// Offline (studied) run: study the whole input, then process it and collect all output.
pub fn run_offline(s: &mut dyn Stretcher, input: &[Vec<f32>]) -> Vec<Vec<f32>> {
    let len = input[0].len();
    s.set_expected_input_duration(len);
    let blocks = |from: usize| -> (Vec<&[f32]>, bool) {
        let n = BLOCK.min(len - from);
        (
            input.iter().map(|c| &c[from..from + n]).collect(),
            from + n >= len,
        )
    };
    for pos in (0..len).step_by(BLOCK) {
        let (b, last) = blocks(pos);
        s.study(&b, last);
    }
    let mut out = vec![Vec::new(); input.len()];
    let mut tmp = vec![vec![0.0; BLOCK]; input.len()];
    for pos in (0..len).step_by(BLOCK) {
        let (b, last) = blocks(pos);
        s.process(&b, last);
        drain(s, &mut out, &mut tmp);
    }
    drain(s, &mut out, &mut tmp);
    out
}

/// Real-time-mode run with the ADR 0001 alignment recipe: feed the start pad as zeros, drop
/// the start delay, send `last`, and cut to `round(len / speed)`.
pub fn run_realtime(s: &mut dyn Stretcher, input: &[Vec<f32>], speed: f64) -> Vec<Vec<f32>> {
    let ch = input.len();
    let len = input[0].len();
    let lat = s.latency();
    let zeros = vec![vec![0.0f32; BLOCK]; ch];
    let mut out = vec![Vec::new(); ch];
    let mut tmp = vec![vec![0.0; BLOCK]; ch];
    let mut pad = lat.start_pad;
    while pad > 0 {
        let z: Vec<&[f32]> = zeros.iter().map(|c| &c[..pad.min(BLOCK)]).collect();
        pad -= s.process(&z, false);
        drain(s, &mut out, &mut tmp);
    }
    for pos in (0..len).step_by(BLOCK) {
        let n = BLOCK.min(len - pos);
        let b: Vec<&[f32]> = input.iter().map(|c| &c[pos..pos + n]).collect();
        s.process(&b, pos + n >= len);
        drain(s, &mut out, &mut tmp);
    }
    drain(s, &mut out, &mut tmp);
    let want = (len as f64 / speed).round() as usize;
    for c in &mut out {
        c.drain(..lat.start_delay.min(c.len()));
        c.truncate(want);
    }
    out
}
