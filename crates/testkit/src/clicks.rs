// SPDX-License-Identifier: GPL-3.0-or-later
//! Click and discontinuity detection.
//!
//! A click is a jump in the second difference `x[i+1] − 2x[i] + x[i−1]`. For smooth
//! audio that value changes slowly, so each short block's peak is compared with the
//! median peak of the blocks around it.

/// Settings for [`ClickDetector::find`]. [`Default`] suits music and test tones.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClickDetector {
    /// Block length in ms; a click is reported once per block.
    pub block_ms: f64,
    /// Blocks within this many ms on each side form the local baseline.
    pub context_ms: f64,
    /// How far a block's peak must rise above the local baseline, in dB.
    pub threshold_db: f64,
    /// Peaks below this absolute second difference are never clicks.
    pub floor: f32,
}

impl Default for ClickDetector {
    fn default() -> Self {
        Self {
            block_ms: 5.0,
            context_ms: 50.0,
            threshold_db: 12.0,
            floor: 1e-3,
        }
    }
}

impl ClickDetector {
    /// Frame positions of detected clicks in mono `x`, in ascending order.
    pub fn find(&self, x: &[f32], sr: u32) -> Vec<usize> {
        let block = ((self.block_ms * f64::from(sr) / 1000.0) as usize).max(1);
        let context = ((self.context_ms / self.block_ms) as usize).max(1);
        let ratio = 10f32.powf(self.threshold_db as f32 / 20.0);
        // Peak |second difference| and its position, per block.
        let peaks: Vec<(f32, usize)> = (0..x.len().div_ceil(block))
            .map(|b| {
                let lo = (b * block).max(1);
                let hi = ((b + 1) * block).min(x.len().saturating_sub(1));
                (lo..hi)
                    .map(|i| ((x[i + 1] - 2.0 * x[i] + x[i - 1]).abs(), i))
                    .fold((0.0, lo), |m, v| if v.0 > m.0 { v } else { m })
            })
            .collect();
        let mut clicks: Vec<(f32, usize)> = Vec::new();
        let mut last_block = usize::MAX - 1;
        for (b, &(peak, pos)) in peaks.iter().enumerate() {
            if peak < self.floor {
                continue;
            }
            let mut around: Vec<f32> = (b.saturating_sub(context)
                ..(b + context + 1).min(peaks.len()))
                .filter(|&j| j != b)
                .map(|j| peaks[j].0)
                .collect();
            around.sort_by(f32::total_cmp);
            let baseline = around.get(around.len() / 2).copied().unwrap_or(0.0);
            if peak <= baseline * ratio {
                continue;
            }
            // A step can straddle two blocks: keep only the larger of adjacent hits.
            match clicks.last_mut() {
                Some(prev) if b == last_block + 1 => {
                    if peak > prev.0 {
                        *prev = (peak, pos);
                    }
                }
                _ => clicks.push((peak, pos)),
            }
            last_block = b;
        }
        clicks.into_iter().map(|(_, pos)| pos).collect()
    }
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
        assert!(clicks[0].abs_diff(24_000) <= 1, "{clicks:?}");
    }

    #[test]
    fn finds_a_small_step() {
        let mut x = sine(48_000, 1.0, 440.0, 0.5);
        for v in &mut x[30_000..] {
            *v += 0.01; // a -40 dBFS DC step
        }
        let clicks = find_clicks(&x, 48_000);
        assert_eq!(clicks.len(), 1, "{clicks:?}");
        assert!(clicks[0].abs_diff(30_000) <= 1, "{clicks:?}");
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

    #[test]
    #[should_panic(expected = "1 click(s) at frames 12000")]
    fn assertion_reports_positions() {
        let mut x = sine(48_000, 0.5, 440.0, 0.5);
        x[12_000] += 0.2;
        assert_no_clicks(&x, 48_000);
    }
}
