// SPDX-License-Identifier: GPL-3.0-or-later
//! Onset-based transient timing.
//!
//! The peak of a stretched click drifts (up to 20 ms at 25% speed, ADR 0001), so
//! timing tests use the start of the energy rise instead: an onset is a 1 ms hop whose
//! energy rises `rise_db` above the mean of the preceding `history_ms`. The time is then
//! refined to the first sample whose power crosses that threshold.
//!
//! Limits: this is for sharp transients (clicks, drum hits, plucks). A slow attack,
//! one whose energy rises by less than `rise_db` within about `history_ms`, such as a
//! bowed note or a fade-in, is never detected, because the background rises with it.
//! A single-sample click over loud broadband material adds too little energy to a hop
//! to be seen.

/// Settings for [`OnsetDetector::find`]. [`Default`] suits clicks and drum hits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OnsetDetector {
    /// Hop length of the energy envelope in ms.
    pub hop_ms: f64,
    /// Length of the background window before each hop, in ms.
    pub history_ms: f64,
    /// Rise of hop energy above the background that counts as an onset, in dB.
    pub rise_db: f64,
    /// Hops quieter than this (dBFS, RMS) are never onsets.
    pub floor_dbfs: f64,
    /// Minimum gap between two onsets, in ms; suppresses doubled detections.
    pub min_gap_ms: f64,
}

impl Default for OnsetDetector {
    fn default() -> Self {
        Self {
            hop_ms: 1.0,
            history_ms: 20.0,
            rise_db: 10.0,
            floor_dbfs: -60.0,
            min_gap_ms: 50.0,
        }
    }
}

impl OnsetDetector {
    /// Onset times of mono `x`, in seconds, ascending.
    pub fn find(&self, x: &[f32], sr: u32) -> Vec<f64> {
        let ms = |v: f64| ((v * f64::from(sr) / 1000.0) as usize).max(1);
        let (hop, history, gap) = (ms(self.hop_ms), ms(self.history_ms), ms(self.min_gap_ms));
        let hist_hops = (history / hop).max(1);
        let rise = 10f64.powf(self.rise_db / 10.0);
        let floor = 10f64.powf(self.floor_dbfs / 10.0);
        let energy: Vec<f64> = x
            .chunks(hop)
            .map(|c| c.iter().map(|&v| f64::from(v).powi(2)).sum::<f64>() / c.len() as f64)
            .collect();
        let mut out = Vec::new();
        let mut next_allowed = 0usize;
        for (k, &e) in energy.iter().enumerate() {
            let past = &energy[k.saturating_sub(hist_hops)..k];
            let background = past.iter().sum::<f64>() / past.len().max(1) as f64;
            let threshold = (background * rise).max(floor);
            if e <= threshold || k * hop < next_allowed {
                continue;
            }
            // Refine: first sample from the previous hop on whose power crosses the threshold.
            let lo = k.saturating_sub(1) * hop;
            let hi = ((k + 1) * hop).min(x.len());
            let i = (lo..hi)
                .find(|&i| f64::from(x[i]).powi(2) > threshold)
                .unwrap_or(k * hop);
            out.push(i as f64 / f64::from(sr));
            next_allowed = i + gap;
        }
        out
    }
}

/// Onset times of mono `x` in seconds, with the default [`OnsetDetector`].
pub fn onsets(x: &[f32], sr: u32) -> Vec<f64> {
    OnsetDetector::default().find(x, sr)
}

/// Assert that `found` onsets match `expected` one to one, each within `tolerance` seconds.
///
/// A different count (a missing or doubled transient) fails too.
///
/// # Panics
/// Listing every expected time with its error in ms.
#[track_caller]
pub fn assert_onsets(found: &[f64], expected: &[f64], tolerance: f64) {
    let errors: Vec<f64> = found.iter().zip(expected).map(|(f, e)| f - e).collect();
    let ok = found.len() == expected.len() && errors.iter().all(|e| e.abs() <= tolerance);
    let report: Vec<String> = expected
        .iter()
        .zip(&errors)
        .map(|(e, d)| format!("{e:.4} s: {:+.2} ms", d * 1000.0))
        .collect();
    assert!(
        ok,
        "onsets: found {}, expected {} (tolerance ±{:.2} ms)\n  {}",
        found.len(),
        expected.len(),
        tolerance * 1000.0,
        report.join("\n  ")
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::{click_positions, click_track, sine};

    fn expected_secs(sr: u32, secs: f64, period: f64) -> Vec<f64> {
        click_positions(sr, secs, period)
            .iter()
            .map(|&p| p as f64 / f64::from(sr))
            .collect()
    }

    #[test]
    fn click_track_onsets_are_sample_exact() {
        let x = click_track(48_000, 2.0, 0.25, 0.5);
        assert_onsets(&onsets(&x, 48_000), &expected_secs(48_000, 2.0, 0.25), 1e-9);
    }

    #[test]
    fn clicks_over_a_quiet_tone() {
        let tone = sine(44_100, 2.0, 220.0, 0.02);
        let clicks = click_track(44_100, 2.0, 0.5, 0.8);
        let x: Vec<f32> = tone.iter().zip(&clicks).map(|(a, b)| a + b).collect();
        // The tone itself starts at 0 s.
        let mut expected = vec![0.0];
        expected.extend(expected_secs(44_100, 2.0, 0.5));
        assert_onsets(&onsets(&x, 44_100), &expected, 0.001);
    }

    #[test]
    fn smeared_transient_onset_is_its_start_not_its_peak() {
        // A 20 ms rising ramp burst starting at 0.5 s; its peak is at 0.52 s.
        let sr = 48_000;
        let mut x = vec![0.0f32; sr as usize];
        for i in 0..960 {
            x[24_000 + i] = 0.5 * i as f32 / 960.0 * if i % 2 == 0 { 1.0 } else { -1.0 };
        }
        let found = onsets(&x, sr);
        assert_onsets(&found, &[0.5], 0.002);
    }

    #[test]
    fn steady_tone_has_no_onsets_after_its_start() {
        let found = onsets(&sine(48_000, 1.0, 100.0, 0.5), 48_000);
        assert_eq!(found.len(), 1, "{found:?}");
        assert!(found[0] < 0.001);
    }

    #[test]
    #[should_panic(expected = "found 1, expected 2")]
    fn missing_onset_fails() {
        assert_onsets(&[0.1], &[0.1, 0.2], 0.005);
    }
}
