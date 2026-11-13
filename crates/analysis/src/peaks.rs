// SPDX-License-Identifier: GPL-3.0-or-later
//! Min/max waveform overview.

/// A min/max overview: one `(min, max)` pair per bin, over all channels mixed together
/// (the extreme of any channel). Bins cover the whole signal evenly.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Peaks {
    bins: Vec<(f32, f32)>,
}

impl Peaks {
    /// Computes `bins` bins from interleaved samples. A trailing partial frame is ignored.
    /// Empty input, zero channels or zero bins give an empty overview. When there are fewer
    /// frames than bins, the result has one bin per frame. Non-finite samples count as 0.
    pub fn compute(interleaved: &[f32], channels: usize, bins: usize) -> Self {
        let frames = interleaved.len().checked_div(channels).unwrap_or(0);
        let n = bins.min(frames);
        let out = (0..n)
            .map(|i| {
                // Integer bounds so that the bins tile the signal exactly.
                let (s, e) = (span(i, frames, n), span(i + 1, frames, n));
                let mut mm = (f32::MAX, f32::MIN);
                for &x in &interleaved[s * channels..e * channels] {
                    let x = if x.is_finite() { x } else { 0.0 };
                    mm = (mm.0.min(x), mm.1.max(x));
                }
                mm
            })
            .collect();
        Self { bins: out }
    }

    /// The `(min, max)` pairs.
    pub fn bins(&self) -> &[(f32, f32)] {
        &self.bins
    }

    pub fn len(&self) -> usize {
        self.bins.len()
    }

    pub fn is_empty(&self) -> bool {
        self.bins.is_empty()
    }

    /// Merges (or repeats) bins into exactly `width` columns, for drawing at a given width.
    /// Merging keeps the extremes, so a peak is never lost. Empty stays empty.
    pub fn resample(&self, width: usize) -> Self {
        let n = self.bins.len();
        if n == 0 || width == 0 {
            return Self::default();
        }
        let out = (0..width)
            .map(|i| {
                let s = span(i, n, width);
                let e = span(i + 1, n, width).max(s + 1);
                self.bins[s..e]
                    .iter()
                    .fold((f32::MAX, f32::MIN), |a, b| (a.0.min(b.0), a.1.max(b.1)))
            })
            .collect();
        Self { bins: out }
    }
}

/// `i * len / parts` without overflow on 32-bit targets (mobile).
fn span(i: usize, len: usize, parts: usize) -> usize {
    (i as u64 * len as u64 / parts as u64) as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ramp_bins_cover_the_range() {
        let x: Vec<f32> = (0..100).map(|i| i as f32).collect();
        let p = Peaks::compute(&x, 1, 10);
        assert_eq!(p.len(), 10);
        assert_eq!(p.bins()[0], (0.0, 9.0));
        assert_eq!(p.bins()[9], (90.0, 99.0));
    }

    #[test]
    fn uneven_split_loses_no_sample() {
        let x: Vec<f32> = (0..101).map(|i| i as f32).collect();
        let p = Peaks::compute(&x, 1, 7);
        assert_eq!(p.bins()[0].0, 0.0);
        assert_eq!(p.bins()[6].1, 100.0);
        // Adjacent bins tile: each starts right after the previous max.
        for w in p.bins().windows(2) {
            assert_eq!(w[1].0, w[0].1 + 1.0);
        }
    }

    #[test]
    fn channels_use_the_extreme_of_any_channel() {
        // L is quiet, R has a spike in the second frame.
        let x = [0.1, 0.0, 0.1, -0.9, 0.1, 0.0, 0.1, 0.0];
        let p = Peaks::compute(&x, 2, 1);
        assert_eq!(p.bins(), &[(-0.9, 0.1)]);
    }

    #[test]
    fn a_single_click_survives_resampling() {
        let mut x = vec![0.0f32; 10_000];
        x[7_777] = 1.0;
        let p = Peaks::compute(&x, 1, 1000).resample(80);
        assert_eq!(p.len(), 80);
        assert_eq!(p.bins().iter().filter(|b| b.1 == 1.0).count(), 1);
        assert_eq!(p.bins()[62].1, 1.0);
    }

    #[test]
    fn degenerate_inputs_are_empty_or_short() {
        assert!(Peaks::compute(&[], 1, 10).is_empty());
        assert!(Peaks::compute(&[1.0], 0, 10).is_empty());
        assert!(Peaks::compute(&[1.0], 1, 0).is_empty());
        assert_eq!(Peaks::compute(&[0.5, -0.5], 1, 10).len(), 2);
        assert!(Peaks::default().resample(5).is_empty());
        // Upsampling repeats bins.
        assert_eq!(Peaks::compute(&[0.5, -0.5], 1, 2).resample(4).len(), 4);
    }

    #[test]
    fn non_finite_samples_do_not_poison_bins() {
        let p = Peaks::compute(&[f32::NAN, 0.5, f32::INFINITY, -0.5], 1, 1);
        assert_eq!(p.bins(), &[(-0.5, 0.5)]);
    }

    #[test]
    fn sine_peaks_near_amplitude() {
        let x: Vec<f32> = (0..48_000)
            .map(|i| 0.5 * (i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin())
            .collect();
        let p = Peaks::compute(&x, 1, 20);
        assert!(p.bins().iter().all(|b| b.1 > 0.49 && b.0 < -0.49));
    }
}
