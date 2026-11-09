// SPDX-License-Identifier: GPL-3.0-or-later
//! Deterministic test signal generators, at any sample rate.
//!
//! Every generator returns mono `f32` samples of length [`frames`]`(sr, secs)`,
//! except [`stereo_pattern`], which returns interleaved stereo.

use std::f64::consts::TAU;

/// Number of frames in `secs` seconds at `sr` Hz, rounded to the nearest frame.
pub fn frames(sr: u32, secs: f64) -> usize {
    (secs * f64::from(sr)).round() as usize
}

/// A sine of `freq` Hz and peak amplitude `amp`, starting at phase 0.
pub fn sine(sr: u32, secs: f64, freq: f64, amp: f32) -> Vec<f32> {
    let w = TAU * freq / f64::from(sr);
    (0..frames(sr, secs))
        .map(|i| amp * (w * i as f64).sin() as f32)
        .collect()
}

/// A logarithmic (exponential) chirp sweeping from `f0` to `f1` Hz over the whole signal.
pub fn log_chirp(sr: u32, secs: f64, f0: f64, f1: f64, amp: f32) -> Vec<f32> {
    let k = (f1 / f0).ln() / secs;
    (0..frames(sr, secs))
        .map(|i| {
            let t = i as f64 / f64::from(sr);
            amp * (TAU * f0 * ((k * t).exp() - 1.0) / k).sin() as f32
        })
        .collect()
}

/// Frame positions of the clicks in [`click_track`]: every `period` seconds,
/// starting half a period in so that each click has silence before it.
pub fn click_positions(sr: u32, secs: f64, period: f64) -> Vec<usize> {
    let n = frames(sr, secs);
    let mut out = Vec::new();
    let mut t = period / 2.0;
    while frames(sr, t) < n {
        out.push(frames(sr, t));
        t += period;
    }
    out
}

/// Single-sample clicks of amplitude `amp` at [`click_positions`], silence elsewhere.
pub fn click_track(sr: u32, secs: f64, period: f64, amp: f32) -> Vec<f32> {
    let mut v = vec![0.0; frames(sr, secs)];
    for p in click_positions(sr, secs, period) {
        v[p] = amp;
    }
    v
}

/// The stereo reference pattern (interleaved L, R) that the format fixtures are encoded from.
///
/// - L = 0.3 sin(440 Hz) + 0.3 linear chirp 100 → 5100 Hz + a 0.6 click at 1.000 s
/// - R = 0.3 sin(660 Hz) + 0.3 the same chirp
///
/// The channels differ, so swapped channels are detectable, and the chirp makes
/// cross-correlation unambiguous.
pub fn stereo_pattern(sr: u32, secs: f64) -> Vec<f32> {
    let n = frames(sr, secs);
    let click = frames(sr, 1.0);
    let mut out = Vec::with_capacity(2 * n);
    for i in 0..n {
        let t = i as f64 / f64::from(sr);
        let chirp = 0.3 * (TAU * (100.0 * t + 2500.0 * t * t / secs)).sin();
        let l = 0.3 * (TAU * 440.0 * t).sin() + chirp + if i == click { 0.6 } else { 0.0 };
        let r = 0.3 * (TAU * 660.0 * t).sin() + chirp;
        out.push(l as f32);
        out.push(r as f32);
    }
    out
}

/// Interleave equally long channels into one buffer (`[L0, R0, L1, R1, ...]` for stereo).
pub fn interleave(channels: &[&[f32]]) -> Vec<f32> {
    let n = channels.first().map_or(0, |c| c.len());
    assert!(
        channels.iter().all(|c| c.len() == n),
        "channel lengths differ"
    );
    (0..n)
        .flat_map(|i| channels.iter().map(move |c| c[i]))
        .collect()
}

/// Extract channel `ch` of an interleaved buffer with `channels` channels.
pub fn channel(interleaved: &[f32], channels: usize, ch: usize) -> Vec<f32> {
    interleaved
        .iter()
        .skip(ch)
        .step_by(channels)
        .copied()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_follow_sample_rate() {
        assert_eq!(sine(44_100, 1.5, 440.0, 1.0).len(), 66_150);
        assert_eq!(log_chirp(48_000, 0.5, 100.0, 8000.0, 1.0).len(), 24_000);
        assert_eq!(stereo_pattern(48_000, 10.0).len(), 960_000);
    }

    #[test]
    fn clicks_land_on_their_positions() {
        let x = click_track(48_000, 1.0, 0.25, 0.5);
        assert_eq!(
            click_positions(48_000, 1.0, 0.25),
            [6000, 18000, 30000, 42000]
        );
        assert_eq!(x.iter().filter(|&&v| v != 0.0).count(), 4);
        assert_eq!(x[18_000], 0.5);
    }

    #[test]
    fn interleave_round_trips() {
        let x = stereo_pattern(8000, 0.1);
        let (l, r) = (channel(&x, 2, 0), channel(&x, 2, 1));
        assert_ne!(l, r);
        assert_eq!(interleave(&[&l, &r]), x);
    }
}
