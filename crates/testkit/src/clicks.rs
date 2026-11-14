// SPDX-License-Identifier: GPL-3.0-or-later
//! Click and discontinuity detection by linear prediction.
//!
//! Tones and mixes of a few partials (test signals, sustained music) are almost perfectly
//! predictable from their last few samples. Each block gets its own linear predictor
//! (least squares over the block). A sample whose prediction error is far above the
//! block's median error is a discontinuity: a spike, a dropped or repeated stretch of
//! samples, or a loop seam. The median is taken over samples, not over block peaks, so
//! glitches repeating every audio callback can't raise their own baseline, and
//! high-frequency content doesn't hide jumps the way a second-difference test does.
//!
//! Limits: noise-like content is unpredictable, so small glitches in it go unseen
//! (there are no false alarms, it is simply less sensitive). The first `order` samples
//! are not checked, and a jump of exactly whole periods of a pure tone is invisible.

/// Settings for [`ClickDetector::find`]. [`Default`] suits test tones and music.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClickDetector {
    /// Predictor order: enough to model `order / 2` partials.
    pub order: usize,
    /// Block length in ms; each block gets its own predictor and median error.
    pub block_ms: f64,
    /// How far an error must rise above the block's median error, in dB.
    pub threshold_db: f64,
    /// Errors below this absolute value are never clicks.
    pub floor: f64,
}

impl Default for ClickDetector {
    fn default() -> Self {
        Self {
            order: 16,
            block_ms: 20.0,
            threshold_db: 20.0,
            floor: 1e-3,
        }
    }
}

impl ClickDetector {
    /// Frame positions of detected clicks in mono `x`, in ascending order. Errors within
    /// `order` samples of each other belong to one click, reported at its first sample.
    pub fn find(&self, x: &[f32], sr: u32) -> Vec<usize> {
        let p = self.order.max(1);
        let block = ((self.block_ms * f64::from(sr) / 1000.0) as usize).max(4 * p);
        let ratio = 10f64.powf(self.threshold_db / 20.0);
        let x: Vec<f64> = x.iter().map(|&v| f64::from(v)).collect();
        let mut clicks = Vec::new();
        let mut last_hit: Option<usize> = None;
        for start in (p..x.len()).step_by(block) {
            let rows = start..(start + block).min(x.len());
            // Fit, then refit without the rows a detected glitch contaminates (the glitch
            // and the `p` predictions that use it), so dense glitches can't spoil the fit.
            let mut skip = vec![false; rows.len()];
            let (mut err, mut threshold) = (Vec::new(), 0.0);
            for _ in 0..4 {
                let c = fit(&x, rows.clone(), &skip, p);
                err = rows
                    .clone()
                    .map(|n| (x[n] - dot(&c, &x[n - p..n])).abs())
                    .collect();
                let mut sorted = err.clone();
                sorted.sort_by(f64::total_cmp);
                threshold = (sorted[sorted.len() / 2] * ratio).max(self.floor);
                let mut next = vec![false; rows.len()];
                for i in (0..err.len()).filter(|&i| err[i] > threshold) {
                    next[i..(i + p + 1).min(err.len())].fill(true);
                }
                if next == skip {
                    break;
                }
                skip = next;
            }
            for (i, &e) in err.iter().enumerate() {
                if e > threshold {
                    let n = rows.start + i;
                    if last_hit.is_none_or(|l| n > l + p) {
                        clicks.push(n);
                    }
                    last_hit = Some(n);
                }
            }
        }
        clicks
    }
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

/// Least-squares predictor `c` (x[n] ≈ Σ c[i]·x[n−p+i]) over the rows not skipped,
/// with a tiny ridge so pure tones (singular systems) still solve.
#[allow(clippy::needless_range_loop)] // matrix index math reads clearer with indices
fn fit(x: &[f64], rows: std::ops::Range<usize>, skip: &[bool], p: usize) -> Vec<f64> {
    let mut m = vec![vec![0.0; p + 1]; p]; // normal equations, right-hand side in column p
    for n in rows.clone().filter(|n| !skip[n - rows.start]) {
        let h = &x[n - p..n];
        for i in 0..p {
            for j in 0..=i {
                m[i][j] += h[i] * h[j];
            }
            m[i][p] += h[i] * x[n];
        }
    }
    let ridge = 1e-9 * (0..p).map(|i| m[i][i]).sum::<f64>() / p as f64 + 1e-300;
    for i in 0..p {
        for j in 0..i {
            m[j][i] = m[i][j];
        }
        m[i][i] += ridge;
    }
    // Gaussian elimination; the matrix is symmetric positive definite.
    for k in 0..p {
        for i in k + 1..p {
            let f = m[i][k] / m[k][k];
            for j in k..=p {
                m[i][j] -= f * m[k][j];
            }
        }
    }
    let mut c = vec![0.0; p];
    for i in (0..p).rev() {
        c[i] = (m[i][p] - (i + 1..p).map(|j| m[i][j] * c[j]).sum::<f64>()) / m[i][i];
    }
    c
}

/// Frame positions of clicks in mono `x`, with the default [`ClickDetector`].
pub fn find_clicks(x: &[f32], sr: u32) -> Vec<usize> {
    ClickDetector::default().find(x, sr)
}

/// Assert that mono `x` has no clicks (default [`ClickDetector`]).
///
/// # Panics
/// Listing the first click positions in frames and seconds.
#[track_caller]
pub fn assert_no_clicks(x: &[f32], sr: u32) {
    let clicks = find_clicks(x, sr);
    let shown: Vec<String> = clicks
        .iter()
        .take(10)
        .map(|&p| format!("{p} ({:.4} s)", p as f64 / f64::from(sr)))
        .collect();
    assert!(
        clicks.is_empty(),
        "{} click(s) at frames {}",
        clicks.len(),
        shown.join(", ")
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::{click_positions, click_track, log_chirp, sine};

    #[test]
    fn clean_signals_have_no_clicks() {
        for f in [50.0, 440.0, 5000.0, 15_000.0] {
            assert_no_clicks(&sine(48_000, 1.0, f, 0.9), 48_000);
        }
        assert_no_clicks(&log_chirp(44_100, 2.0, 50.0, 16_000.0, 0.5), 44_100);
        assert_no_clicks(&[0.0; 4800], 48_000);
    }

    #[test]
    fn finds_a_phase_jump() {
        let mut x = sine(48_000, 1.0, 440.0, 0.5);
        x.drain(24_000..24_030); // drop 30 samples: a phase discontinuity
        let clicks = find_clicks(&x, 48_000);
        assert_eq!(clicks.len(), 1, "{clicks:?}");
        assert!(clicks[0].abs_diff(24_000) <= 2, "{clicks:?}");
    }

    #[test]
    fn finds_a_small_step() {
        let mut x = sine(48_000, 1.0, 440.0, 0.5);
        for v in &mut x[30_000..] {
            *v += 0.01; // a -40 dBFS DC step
        }
        let clicks = find_clicks(&x, 48_000);
        assert_eq!(clicks.len(), 1, "{clicks:?}");
        assert!(clicks[0].abs_diff(30_000) <= 2, "{clicks:?}");
    }

    #[test]
    fn finds_every_click_of_a_click_track() {
        let x = click_track(48_000, 2.0, 0.25, 0.5);
        let found = find_clicks(&x, 48_000);
        let expected = click_positions(48_000, 2.0, 0.25);
        assert_eq!(found.len(), expected.len());
        for (f, e) in found.iter().zip(&expected) {
            assert!(f.abs_diff(*e) <= 1, "{f} vs {e}");
        }
    }

    fn mix(sr: u32, secs: f64, parts: &[f64]) -> Vec<f32> {
        let tones: Vec<Vec<f32>> = parts.iter().map(|&f| sine(sr, secs, f, 0.25)).collect();
        (0..tones[0].len())
            .map(|i| tones.iter().map(|t| t[i]).sum())
            .collect()
    }

    /// Asserts one click within 2 frames of each expected position, and no others.
    fn assert_clicks_at(found: &[usize], expected: &[usize]) {
        assert_eq!(found.len(), expected.len(), "found {found:?}");
        for (f, e) in found.iter().zip(expected) {
            assert!(f.abs_diff(*e) <= 2, "{f} vs {e}");
        }
    }

    #[test]
    fn music_like_mix_and_noise_have_no_clicks() {
        assert_no_clicks(&mix(48_000, 1.0, &[220.0, 3300.0, 7100.0]), 48_000);
        let mut seed = 1u32;
        let noise: Vec<f32> = (0..48_000)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 8) as f32 / (1u32 << 24) as f32 - 0.5
            })
            .collect();
        assert_no_clicks(&noise, 48_000);
    }

    /// Review regression: a glitch in every 256-frame callback must not hide itself.
    #[test]
    fn finds_a_spike_in_every_callback() {
        let mut x = sine(48_000, 1.0, 440.0, 0.5);
        let at: Vec<usize> = (100..x.len()).step_by(256).collect();
        for &i in &at {
            x[i] += 0.05;
        }
        assert_clicks_at(&find_clicks(&x, 48_000), &at);
    }

    /// Review regression: 37 frames dropped from every 256-frame callback.
    #[test]
    fn finds_dropped_frames_in_every_callback() {
        let src = sine(48_000, 1.5, 440.0, 0.5);
        let x: Vec<f32> = src
            .as_chunks::<256>()
            .0
            .iter()
            .flat_map(|c| c[..219].to_vec())
            .collect();
        let at: Vec<usize> = (219..x.len()).step_by(219).collect();
        assert_clicks_at(&find_clicks(&x, 48_000), &at);
    }

    /// Review regression: high partials must not mask a jump.
    #[test]
    fn finds_a_jump_in_high_tones() {
        for f in [5000.0, 10_000.0] {
            let mut x = sine(48_000, 1.0, f, 0.5);
            x.drain(20_000..20_273);
            assert_clicks_at(&find_clicks(&x, 48_000), &[20_000]);
        }
    }

    /// Review regression: loop seams in a 220 + 3300 + 7100 Hz mix.
    #[test]
    fn finds_loop_seams_in_a_mix() {
        let x = mix(48_000, 1.0, &[220.0, 3300.0, 7100.0]);
        let (a, b) = (10_007, 30_011);
        let mut looped = x[..b].to_vec();
        looped.extend_from_slice(&x[a..b]);
        looped.extend_from_slice(&x[a..b]);
        assert_clicks_at(&find_clicks(&looped, 48_000), &[b, 2 * b - a]);
    }

    #[test]
    #[should_panic(expected = "1 click(s) at frames 12000")]
    fn assertion_reports_positions() {
        let mut x = sine(48_000, 0.5, 440.0, 0.5);
        x[12_000] += 0.2;
        assert_no_clicks(&x, 48_000);
    }
}
