// SPDX-License-Identifier: GPL-3.0-or-later
//! Manual tempo grid and tap tempo (`SPEC-LOOP-030`, `SPEC-LOOP-031`).
//! Grid times are seconds of the original song, so speed never changes them.

use crate::{Clamped, LoopRegion, RangeWarning, Speed, Time};

/// What a snap or loop length counts in (`SPEC-LOOP-031` AC1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SnapUnit {
    /// One beat (default).
    #[default]
    Beat,
    /// One bar.
    Bar,
}

/// Constant-tempo grid: beat `k` lies at `downbeat + k * 60 / bpm`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TempoGrid {
    bpm: f64,
    /// Source time of a bar's first beat.
    pub downbeat: Time,
    beats_per_bar: u8,
}

impl TempoGrid {
    /// Builds a grid; BPM is clamped to 20..=300 and rounded to 0.01,
    /// beats per bar to 1..=16.
    pub fn new(bpm: f64, downbeat: Time, beats_per_bar: u8) -> Clamped<TempoGrid> {
        let used = if bpm.is_nan() {
            120.0
        } else {
            (bpm.clamp(20.0, 300.0) * 100.0).round() / 100.0
        };
        let bars = beats_per_bar.clamp(1, 16);
        let warning =
            (bpm.is_nan() || (bpm - used).abs() > 0.005 || bars != beats_per_bar).then(|| {
                RangeWarning {
                    what: "tempo grid",
                    requested: format!("{bpm} bpm, {beats_per_bar} beats/bar"),
                    used: format!("{used} bpm, {bars} beats/bar"),
                }
            });
        Clamped {
            value: TempoGrid {
                bpm: used,
                downbeat,
                beats_per_bar: bars,
            },
            warning,
        }
    }

    /// Source tempo in BPM.
    pub fn bpm(&self) -> f64 {
        self.bpm
    }

    /// Beats per bar, 1..=16.
    pub fn beats_per_bar(&self) -> u8 {
        self.beats_per_bar
    }

    /// Seconds of source time per beat.
    pub fn beat_len(&self) -> f64 {
        60.0 / self.bpm
    }

    /// Source time of beat `k` (any integer, relative to the downbeat).
    pub fn beat_time(&self, k: i64) -> Time {
        Time::from_secs(self.downbeat.secs() + k as f64 * self.beat_len())
    }

    /// Fractional beat index of `t`.
    pub fn beat_at(&self, t: Time) -> f64 {
        (t.secs() - self.downbeat.secs()) / self.beat_len()
    }

    /// Length in beats of one snap unit.
    pub fn unit_beats(&self, unit: SnapUnit) -> u8 {
        match unit {
            SnapUnit::Beat => 1,
            SnapUnit::Bar => self.beats_per_bar,
        }
    }

    /// `t` snapped to the nearest beat or bar line (ties round up).
    pub fn snap(&self, t: Time, unit: SnapUnit) -> Time {
        let n = i64::from(self.unit_beats(unit));
        // `as` saturates on huge or non-finite input; keep `k * n` in range.
        let k = (self.beat_at(t) / n as f64 + 0.5).floor() as i64;
        self.beat_time(k.saturating_mul(n))
    }

    /// "Loop N beats/bars from A" (N clamped to 1..=64), ending at `A + N units`.
    pub fn loop_from(
        &self,
        a: Time,
        n: u32,
        unit: SnapUnit,
        duration: Time,
    ) -> Clamped<LoopRegion> {
        let len = f64::from(n.clamp(1, 64)) * f64::from(self.unit_beats(unit)) * self.beat_len();
        LoopRegion::new(a, Time::from_secs(a.secs() + len), duration)
    }

    /// Halves the BPM, clamped.
    pub fn halved(&self) -> Clamped<TempoGrid> {
        Self::new(self.bpm / 2.0, self.downbeat, self.beats_per_bar)
    }

    /// Doubles the BPM, clamped.
    pub fn doubled(&self) -> Clamped<TempoGrid> {
        Self::new(self.bpm * 2.0, self.downbeat, self.beats_per_bar)
    }
}

/// Source BPM from tap times (seconds, ascending) played at `speed`.
/// A gap over 2 s starts a new series; only the last series counts and it
/// needs at least 4 taps. Result is the median interval as BPM, times
/// `100 / speed` (`SPEC-LOOP-030` AC2).
pub fn tap_tempo(taps: &[f64], speed: Speed) -> Option<f64> {
    let start = taps
        .windows(2)
        .rposition(|w| w[1] - w[0] > 2.0)
        .map_or(0, |i| i + 1);
    let series = &taps[start..];
    if series.len() < 4 {
        return None;
    }
    let mut iv: Vec<f64> = series.windows(2).map(|w| w[1] - w[0]).collect();
    iv.sort_by(f64::total_cmp);
    let m = iv.len() / 2;
    let median = if iv.len() % 2 == 1 {
        iv[m]
    } else {
        (iv[m - 1] + iv[m]) / 2.0
    };
    (median > 0.0).then(|| 60.0 / median * 100.0 / speed.percent())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn t(s: f64) -> Time {
        Time::from_secs(s)
    }
    fn grid() -> TempoGrid {
        TempoGrid::new(120.0, t(1.0), 4).value
    }

    #[test]
    fn beat_conversion_round_trips_for_any_integer() {
        let g = grid();
        for k in -20..=20 {
            assert!((g.beat_at(g.beat_time(k)) - k as f64).abs() < 1e-9);
        }
        assert_eq!(g.beat_time(2).secs(), 2.0);
        assert_eq!(g.beat_time(-2).secs(), 0.0);
    }

    #[test]
    fn snaps_to_nearest_beat_and_bar() {
        let g = grid();
        assert_eq!(g.snap(t(1.2), SnapUnit::Beat).secs(), 1.0);
        assert_eq!(g.snap(t(1.3), SnapUnit::Beat).secs(), 1.5);
        assert_eq!(g.snap(t(2.9), SnapUnit::Bar).secs(), 3.0);
        assert_eq!(g.snap(t(0.0), SnapUnit::Bar).secs(), 1.0);
    }

    #[test]
    fn loop_n_units_from_a() {
        let g = grid();
        let r = g.loop_from(t(1.0), 2, SnapUnit::Bar, t(100.0)).value;
        assert!((r.len_secs() - 4.0).abs() < 1e-9);
        let r = g.loop_from(t(1.0), 500, SnapUnit::Beat, t(100.0)).value;
        assert!((r.len_secs() - 32.0).abs() < 1e-9);
    }

    #[test]
    fn grid_is_clamped() {
        let c = TempoGrid::new(500.0, t(0.0), 20);
        assert_eq!((c.value.bpm(), c.value.beats_per_bar()), (300.0, 16));
        assert!(c.warning.is_some());
        assert!(TempoGrid::new(120.004, t(0.0), 4).warning.is_none());
        assert_eq!(grid().halved().value.bpm(), 60.0);
        assert_eq!(grid().doubled().value.bpm(), 240.0);
    }

    #[test]
    fn tap_tempo_median_gap_and_speed() {
        let s100 = Speed::NORMAL;
        let taps = [0.0, 0.5, 1.0, 1.5, 2.1];
        assert!((tap_tempo(&taps, s100).expect("tempo") - 120.0).abs() < 1e-9);
        assert!(tap_tempo(&taps[..3], s100).is_none());
        // A gap resets: the new series has only 3 taps.
        assert!(tap_tempo(&[0.0, 0.5, 1.0, 1.5, 5.0, 5.5, 6.0], s100).is_none());
        let s50 = Speed::from_percent(50.0).value;
        assert!((tap_tempo(&taps, s50).expect("tempo") - 240.0).abs() < 1e-9);
    }

    #[test]
    fn nan_bpm_warns_and_huge_times_do_not_overflow() {
        let g = TempoGrid::new(f64::NAN, Time::from_secs(0.0), 4);
        assert!(g.warning.is_some());
        let g = g.value;
        for x in [1e300, -1e300] {
            let _ = g.snap(Time::from_secs(x), SnapUnit::Bar);
        }
        // Ties round up: 1.25 s at 120 bpm is halfway between beats 2 and 3.
        let s = g.snap(Time::from_secs(1.25), SnapUnit::Beat).secs();
        assert!((s - 1.5).abs() < 1e-9);
    }
}
