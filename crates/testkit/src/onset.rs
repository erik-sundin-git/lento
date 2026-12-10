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
///
/// Do not use it to time stretched audio: a stretcher smears transients, so the detected onset
/// moves with the stretch quality, not the timing (M5-01). Time those with audible onsets.
pub fn onsets(x: &[f32], sr: u32) -> Vec<f64> {
    OnsetDetector::default().find(x, sr)
}

/// Level below a transient's peak at which [`audible_onsets`] times it, in dB.
pub const AUDIBLE_ONSET_DB: f64 = -10.0;

/// Onsets of mono `x` timed where the transient becomes audible, in seconds, ascending.
///
/// [`onsets`] times the first sample above a -60 dBFS floor, which over silence is the
/// stretcher's low pre-ringing (up to 16 ms before the transient's energy at 50% speed
/// with Rubber Band R3). Here each onset [`onsets`] finds is moved to the centre of the
/// first 1 ms window (0.25 ms steps) whose energy is within [`AUDIBLE_ONSET_DB`] of the
/// loudest window in the next 50 ms (up to the next onset): independent of level and
/// of low pre-echo. Resolution 0.25 ms; the window centre reads an isolated impulse 0.25
/// to 0.5 ms early (by its phase against the 0.25 ms grid), so compare onsets measured
/// the same way rather than against exact sample times.
pub fn audible_onsets(x: &[f32], sr: u32) -> Vec<f64> {
    let ms = |v: f64| ((v * f64::from(sr) / 1000.0) as usize).max(1);
    let (win, step, span) = (ms(1.0), ms(0.25), ms(50.0));
    let coarse: Vec<usize> = onsets(x, sr)
        .iter()
        .map(|&t| (t * f64::from(sr)).round() as usize)
        .collect();
    let energy = |i: usize| {
        x[i..(i + win).min(x.len())]
            .iter()
            .map(|&v| f64::from(v).powi(2))
            .sum::<f64>()
    };
    coarse
        .iter()
        .enumerate()
        .map(|(k, &o)| {
            let lo = o.saturating_sub(win);
            let hi = coarse
                .get(k + 1)
                .map_or(o + span, |&n| n.min(o + span))
                .min(x.len());
            let starts: Vec<usize> = (lo..hi.max(lo + 1)).step_by(step).collect();
            let peak = starts.iter().map(|&i| energy(i)).fold(0.0, f64::max);
            let level = peak * 10f64.powf(AUDIBLE_ONSET_DB / 10.0);
            let i = starts
                .iter()
                .copied()
                .find(|&i| energy(i) >= level)
                .unwrap_or(o);
            (i as f64 + win as f64 / 2.0) / f64::from(sr)
        })
        .collect()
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
    fn audible_onset_skips_low_pre_ringing() {
        // A 15 ms pre-ring at -50 dB under a click at 0.5 s (0.5 + 0.25 k).
        let sr = 48_000;
        let mut x = vec![0.0f32; sr as usize];
        for (k, c) in [24_000, 36_000].into_iter().enumerate() {
            for i in 0..720 {
                x[c - 720 + i] = 0.002 * if i % 2 == 0 { 1.0 } else { -1.0 };
            }
            x[c] = 0.4 + 0.2 * k as f32;
        }
        assert_onsets(&onsets(&x, sr), &[0.485, 0.735], 0.001);
        assert_onsets(&audible_onsets(&x, sr), &[0.5, 0.75], 0.0006);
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
