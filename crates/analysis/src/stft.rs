// SPDX-License-Identifier: GPL-3.0-or-later
//! Magnitude STFT over a mono signal, frame by frame, and the shared progress/cancel helper.

use crate::Cancelled;
use rustfft::FftPlanner;
use rustfft::num_complex::Complex;

/// The power of two nearest to `x` (at least 16).
pub(crate) fn nearest_pow2(x: f64) -> usize {
    1usize << (x.max(16.0).log2().round() as u32)
}

/// Maps a stage's own 0..1 progress into `lo..hi` of the whole run; `false` from the
/// callback cancels.
pub(crate) struct Progress<'a> {
    pub cb: &'a mut dyn FnMut(f32) -> bool,
    pub lo: f32,
    pub hi: f32,
}

impl Progress<'_> {
    pub fn at(&mut self, frac: f32) -> Result<(), Cancelled> {
        let p = self.lo + (self.hi - self.lo) * frac.clamp(0.0, 1.0);
        if (self.cb)(p) { Ok(()) } else { Err(Cancelled) }
    }

    pub fn stage(&mut self, lo: f32, hi: f32) {
        self.lo = lo;
        self.hi = hi;
    }
}

/// Calls `f(frame, magnitudes)` for frames `0..=len / hop`; frame `t` is centred on sample
/// `t * hop` (zero padding outside the signal). Magnitudes are `win / 2 + 1` bins, scaled so a
/// full-scale sine peaks near 1. Reports progress every 64 frames.
pub(crate) fn magnitudes(
    mono: &[f32],
    win: usize,
    hop: usize,
    progress: &mut Progress<'_>,
    mut f: impl FnMut(usize, &[f32]),
) -> Result<(), Cancelled> {
    let fft = FftPlanner::<f32>::new().plan_fft_forward(win);
    let window: Vec<f32> = (0..win)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / win as f32).cos())
        .collect();
    let scale = 2.0 / window.iter().sum::<f32>();
    let frames = mono.len() / hop + 1;
    let mut buf = vec![Complex::new(0.0f32, 0.0); win];
    let mut scratch = vec![Complex::new(0.0f32, 0.0); fft.get_inplace_scratch_len()];
    let mut mags = vec![0.0f32; win / 2 + 1];
    let half = (win / 2) as isize;
    for t in 0..frames {
        if t % 64 == 0 {
            progress.at(t as f32 / frames as f32)?;
        }
        let start = (t * hop) as isize - half;
        for (i, b) in buf.iter_mut().enumerate() {
            let s = start + i as isize;
            let v = if s >= 0 && (s as usize) < mono.len() {
                mono[s as usize]
            } else {
                0.0
            };
            *b = Complex::new(v * window[i], 0.0);
        }
        fft.process_with_scratch(&mut buf, &mut scratch);
        for (m, c) in mags.iter_mut().zip(&buf) {
            *m = c.norm() * scale;
        }
        f(t, &mags);
    }
    progress.at(1.0)
}
