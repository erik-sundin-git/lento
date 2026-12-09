// SPDX-License-Identifier: GPL-3.0-or-later
//! Loop-seam checks and beat-grid helpers for the loop and trainer tests.
//!
//! - [`seam_clicks`] / [`assert_no_seam_clicks`]: no discontinuity at any of N loop wraps
//!   (SPEC-LOOP-002 AC2). Works on tonal material, using [`find_clicks`].
//! - [`bpm_click_track`], [`beat_period`], [`onset_tolerance`], [`assert_beat_intervals`]:
//!   click tracks at a tempo and timing checks on their onsets (SPEC-LOOP-031 AC4,
//!   SPEC-LOOP-032 AC3).

use crate::clicks::find_clicks;
use crate::signal::{click_positions, frames};

/// A click found at a loop seam.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SeamClick {
    /// 0-based wrap number (wrap 0 is the first seam).
    pub wrap: usize,
    /// Frame of the click.
    pub frame: usize,
    /// Distance from the seam in frames (negative: before it).
    pub offset: isize,
    /// How far the sample is from a linear extrapolation of the two before it (amplitude).
    pub jump: f64,
}

/// Clicks within `tol_frames` of any of the `wraps` seams, at `first_seam + k * period`
/// (output frames, mono `x`). Seams past the end of `x` are ignored.
pub fn seam_clicks(
    x: &[f32],
    sr: u32,
    first_seam: usize,
    period: usize,
    wraps: usize,
    tol_frames: usize,
) -> Vec<SeamClick> {
    let found = find_clicks(x, sr);
    let mut out = Vec::new();
    for wrap in 0..wraps {
        let seam = first_seam + wrap * period;
        for &frame in found.iter().filter(|&&c| c.abs_diff(seam) <= tol_frames) {
            let jump = if frame >= 2 {
                let p = 2.0 * f64::from(x[frame - 1]) - f64::from(x[frame - 2]);
                (f64::from(x[frame]) - p).abs()
            } else {
                0.0
            };
            out.push(SeamClick {
                wrap,
                frame,
                offset: frame as isize - seam as isize,
                jump,
            });
        }
    }
    out
}

/// Panics, listing each failed wrap with its offset and jump, if [`seam_clicks`] finds any
/// click within 2 ms of a seam. Also panics if `x` is too short to hold all `wraps` seams.
#[track_caller]
pub fn assert_no_seam_clicks(x: &[f32], sr: u32, first_seam: usize, period: usize, wraps: usize) {
    assert!(
        first_seam + (wraps.max(1) - 1) * period < x.len(),
        "output of {} frames is too short for {wraps} wraps of {period} frames",
        x.len()
    );
    let bad = seam_clicks(x, sr, first_seam, period, wraps, frames(sr, 0.002));
    let lines: Vec<String> = bad
        .iter()
        .map(|c| {
            format!(
                "  wrap {}: frame {} ({:+} from seam), jump {:.4}",
                c.wrap, c.frame, c.offset, c.jump
            )
        })
        .collect();
    assert!(
        bad.is_empty(),
        "{} loop seam clicks out of {wraps} wraps:\n{}",
        bad.len(),
        lines.join("\n")
    );
}

/// Click track at `bpm` (one click per beat, half a beat in, as
/// [`click_track`](crate::signal::click_track)). With `beats_per_bar > 0`, every
/// `beats_per_bar`-th click (the first included) has amplitude `amp` and the others
/// `amp / 2`; with 0 all clicks have `amp`.
pub fn bpm_click_track(sr: u32, secs: f64, bpm: f64, beats_per_bar: usize, amp: f32) -> Vec<f32> {
    let mut v = vec![0.0; frames(sr, secs)];
    for (i, p) in click_positions(sr, secs, 60.0 / bpm)
        .into_iter()
        .enumerate()
    {
        v[p] = if beats_per_bar == 0 || i % beats_per_bar == 0 {
            amp
        } else {
            amp / 2.0
        };
    }
    v
}

/// Beat length in output seconds at `bpm` and `speed` (1.0 = 100%): `60 / (bpm × speed)`.
pub fn beat_period(bpm: f64, speed: f64) -> f64 {
    60.0 / (bpm * speed)
}

/// Onset-timing tolerance in seconds for stretched clicks at `speed` (1.0 = 100%).
///
/// From ADR 0001 (Consequences): about ±5 ms nominal, with peaks up to 20 ms off at 25%
/// speed (R3). Here: 5 ms from 50% up, rising linearly to 20 ms at 25% and below.
pub fn onset_tolerance(speed: f64) -> f64 {
    let s = speed.clamp(0.25, 0.5);
    0.005 + (0.5 - s) / 0.25 * 0.015
}

/// Panics unless there are at least two onsets and every interval between consecutive
/// `found` onsets (seconds) equals [`beat_period`]`(bpm, speed)` within `tolerance`.
/// Use [`onset_tolerance`] for stretched audio, or the spec's ±2 ms across a loop wrap.
#[track_caller]
pub fn assert_beat_intervals(found: &[f64], bpm: f64, speed: f64, tolerance: f64) {
    assert!(
        found.len() >= 2,
        "need at least 2 onsets, found {}",
        found.len()
    );
    let want = beat_period(bpm, speed);
    let bad: Vec<String> = found
        .windows(2)
        .enumerate()
        .filter(|(_, w)| ((w[1] - w[0]) - want).abs() > tolerance)
        .map(|(i, w)| {
            format!(
                "  interval {i}: {:.4} s (want {want:.4} ± {tolerance:.4})",
                w[1] - w[0]
            )
        })
        .collect();
    assert!(
        bad.is_empty(),
        "{} beat intervals off:\n{}",
        bad.len(),
        bad.join("\n")
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::onset::onsets;
    use crate::signal::sine;
    use std::panic::catch_unwind;

    const SR: u32 = 48_000;

    fn repeat(loop_x: &[f32], n: usize) -> Vec<f32> {
        loop_x
            .iter()
            .copied()
            .cycle()
            .take(loop_x.len() * n)
            .collect()
    }

    #[test]
    fn clean_seams_pass_on_a_sine() {
        // 0.5 s of 1 kHz = 500 whole periods: seamless.
        let x = repeat(&sine(SR, 0.5, 1000.0, 0.5), 20);
        assert_no_seam_clicks(&x, SR, 24_000, 24_000, 19);
    }

    #[test]
    fn broken_seam_is_caught_and_located() {
        // 0.5003 s loop: every wrap jumps in phase.
        let lp = sine(SR, 0.5003, 1000.0, 0.5);
        let x = repeat(&lp, 10);
        let bad = seam_clicks(&x, SR, lp.len(), lp.len(), 9, 96);
        let wraps: Vec<usize> = bad.iter().map(|c| c.wrap).collect();
        assert_eq!(wraps, (0..9).collect::<Vec<_>>());
        assert!(bad.iter().all(|c| c.jump > 0.1 && c.offset.abs() <= 2));
        assert!(catch_unwind(|| assert_no_seam_clicks(&x, SR, lp.len(), lp.len(), 9)).is_err());
    }

    #[test]
    fn only_the_broken_wrap_is_reported() {
        let mut x = repeat(&sine(SR, 0.5, 1000.0, 0.5), 6);
        for v in &mut x[24_000 * 3..] {
            *v = -*v; // polarity flip at the third seam (wrap index 2)
        }
        let bad = seam_clicks(&x, SR, 24_000, 24_000, 5, 96);
        assert_eq!(bad.iter().map(|c| c.wrap).collect::<Vec<_>>(), [2]);
    }

    #[test]
    fn short_output_panics() {
        let x = sine(SR, 1.0, 1000.0, 0.5);
        assert!(catch_unwind(|| assert_no_seam_clicks(&x, SR, 24_000, 24_000, 5)).is_err());
    }

    #[test]
    fn bpm_track_has_beat_spacing_and_accents() {
        let x = bpm_click_track(SR, 4.0, 120.0, 4, 0.8);
        let pos: Vec<usize> = (0..x.len()).filter(|&i| x[i] != 0.0).collect();
        assert_eq!(pos, click_positions(SR, 4.0, 0.5));
        let amps: Vec<f32> = pos.iter().map(|&i| x[i]).collect();
        assert_eq!(amps, [0.8, 0.4, 0.4, 0.4, 0.8, 0.4, 0.4, 0.4]);
        let flat = bpm_click_track(SR, 4.0, 120.0, 0, 0.8);
        assert!(pos.iter().all(|&i| flat[i] == 0.8));
        // Unprocessed click track (no stretcher): floor-timed onsets are exact here.
        assert_beat_intervals(&onsets(&x, SR), 120.0, 1.0, 0.002);
    }

    #[test]
    fn tolerance_widens_at_slow_speeds() {
        assert_eq!(onset_tolerance(1.5), 0.005);
        assert_eq!(onset_tolerance(0.5), 0.005);
        assert!((onset_tolerance(0.375) - 0.0125).abs() < 1e-12);
        assert!((onset_tolerance(0.25) - 0.02).abs() < 1e-12);
        assert_eq!(onset_tolerance(0.1), onset_tolerance(0.25));
    }

    #[test]
    fn beat_intervals_follow_speed() {
        let p = beat_period(90.0, 0.5);
        let found: Vec<f64> = (0..5).map(|i| 0.4 + i as f64 * p).collect();
        assert_beat_intervals(&found, 90.0, 0.5, 0.002);
        assert!(catch_unwind(|| assert_beat_intervals(&found, 90.0, 1.0, 0.002)).is_err());
        let mut late = found.clone();
        late[3] += 0.01; // one beat 10 ms late
        assert!(catch_unwind(|| assert_beat_intervals(&late, 90.0, 0.5, 0.002)).is_err());
        assert_beat_intervals(&late, 90.0, 0.5, 0.0101);
    }
}
