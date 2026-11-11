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

    /// Length in seconds of one snap unit.
    fn unit_len(&self, unit: SnapUnit) -> f64 {
        f64::from(self.unit_beats(unit)) * self.beat_len()
    }

    /// Index of the unit line nearest `t` (ties round up).
    fn unit_index(&self, t: Time, unit: SnapUnit) -> i64 {
        (self.beat_at(t) / f64::from(self.unit_beats(unit)) + 0.5).floor() as i64
    }

    fn unit_time(&self, k: i64, unit: SnapUnit) -> Time {
        self.beat_time(k.saturating_mul(i64::from(self.unit_beats(unit))))
    }

    /// Snaps A and B (any order) to the nearest unit lines inside the song
    /// (`SPEC-LOOP-031` AC1, AC2). If both land on one line the loop grows to
    /// one unit, at B or, at the song end, by moving A back. The result is a
    /// whole number of units unless the song holds fewer than two unit lines;
    /// then the whole song is the loop and a warning is set. Non-finite input
    /// falls back to [`LoopRegion::new`].
    pub fn snap_loop(
        &self,
        p: Time,
        q: Time,
        unit: SnapUnit,
        duration: Time,
    ) -> Clamped<LoopRegion> {
        let ul = self.unit_len(unit);
        let dur = duration.secs().max(0.0);
        let first = ((0.0 - self.downbeat.secs()) / ul - 1e-9).ceil();
        let last = ((dur - self.downbeat.secs()) / ul + 1e-9).floor();
        if !(p.secs().is_finite() && q.secs().is_finite()) {
            return LoopRegion::new(self.snap(p, unit), self.snap(q, unit), duration);
        }
        if last - first < 1.0 {
            // Fewer than two unit lines inside the song: loop the whole song.
            let mut c = LoopRegion::new(Time::from_secs(0.0), duration, duration);
            c.warning.get_or_insert(RangeWarning {
                what: "snapped loop",
                requested: format!("{:.3}-{:.3} s", p.secs(), q.secs()),
                used: format!("0.000-{dur:.3} s (song shorter than one unit)"),
            });
            return c;
        }
        let (first, last) = (first as i64, last as i64);
        let (lo, hi) = (p.secs().min(q.secs()), p.secs().max(q.secs()));
        let ka = self
            .unit_index(Time::from_secs(lo), unit)
            .clamp(first, last);
        let mut kb = self
            .unit_index(Time::from_secs(hi), unit)
            .clamp(first, last);
        let mut ka = ka;
        if kb <= ka {
            kb = ka + 1;
            if kb > last {
                kb = last;
                ka = last - 1;
            }
        }
        Clamped::ok(LoopRegion::from_checked(
            self.unit_time(ka, unit).secs(),
            self.unit_time(kb, unit).secs(),
            Some(dur),
        ))
    }

    /// Nudges A by `n` snap units (negative = earlier). Stops at 0 and one
    /// unit before B. A starts from its nearest unit line.
    pub fn nudge_a_units(&self, r: LoopRegion, n: i32, unit: SnapUnit) -> LoopRegion {
        let ul = self.unit_len(unit);
        let k = self.unit_index(r.a(), unit).saturating_add(i64::from(n));
        let hi = (r.b().secs() - ul).max(0.0);
        let a = self.unit_time(k, unit).secs().clamp(0.0, hi);
        LoopRegion::from_checked(a, r.b().secs(), None)
    }

    /// Nudges B by `n` snap units. Stops at the song end and one unit after A.
    pub fn nudge_b_units(
        &self,
        r: LoopRegion,
        n: i32,
        unit: SnapUnit,
        duration: Time,
    ) -> LoopRegion {
        let ul = self.unit_len(unit);
        let k = self.unit_index(r.b(), unit).saturating_add(i64::from(n));
        let lo = r.a().secs() + ul;
        let hi = duration.secs().max(lo.min(r.b().secs()));
        let b = self.unit_time(k, unit).secs().clamp(lo.min(hi), hi);
        LoopRegion::from_checked(r.a().secs(), b, Some(duration.secs()))
    }

    /// Moves the whole loop by `n` snap units, keeping its length; stops at 0
    /// and the song end.
    pub fn nudge_loop_units(
        &self,
        r: LoopRegion,
        n: i32,
        unit: SnapUnit,
        duration: Time,
    ) -> LoopRegion {
        let k = self.unit_index(r.a(), unit).saturating_add(i64::from(n));
        r.nudge_whole(self.unit_time(k, unit).secs() - r.a().secs(), duration)
    }

    /// "Loop N beats/bars from A" (N clamped to 1..=64, with a warning
    /// otherwise), ending at `A + N units`.
    pub fn loop_from(
        &self,
        a: Time,
        n: u32,
        unit: SnapUnit,
        duration: Time,
    ) -> Clamped<LoopRegion> {
        let used = n.clamp(1, 64);
        let len = f64::from(used) * self.unit_len(unit);
        let mut c = LoopRegion::new(a, Time::from_secs(a.secs() + len), duration);
        if used != n {
            c.warning = Some(RangeWarning {
                what: "loop length",
                requested: format!("{n} units"),
                used: format!("{used} units"),
            });
        }
        c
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
/// `100 / speed` (`SPEC-LOOP-030` AC2). The result is not clamped to 20..=300
/// (the spec states no limit for tapping); `TempoGrid::new` clamps when it is used.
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

    #[test]
    fn snap_loop_whole_units_and_same_line() {
        let g = grid(); // beat 0.5 s, bar 2 s, downbeat 1.0
        let d = t(100.0);
        let r = g.snap_loop(t(1.1), t(1.9), SnapUnit::Beat, d).value;
        assert_eq!((r.a().secs(), r.b().secs()), (1.0, 2.0));
        // Same line: extends to one unit, never 50 ms.
        let r = g.snap_loop(t(3.01), t(3.04), SnapUnit::Bar, d).value;
        assert_eq!((r.a().secs(), r.b().secs()), (3.0, 5.0));
        for (p, q) in [(0.3, 17.77), (5.0, 5.0), (20.2, 3.3)] {
            let r = g.snap_loop(t(p), t(q), SnapUnit::Bar, d).value;
            let n = r.len_secs() / 2.0;
            assert!(n >= 1.0 && (n - n.round()).abs() < 1e-9);
        }
    }

    #[test]
    fn snap_loop_at_song_start_and_end() {
        let g = grid();
        let r = g.snap_loop(t(0.0), t(0.1), SnapUnit::Beat, t(10.0));
        assert_eq!((r.value.a().secs(), r.value.b().secs()), (0.0, 0.5));
        // Both snap to the last line (10.0): A moves back.
        let r = g.snap_loop(t(9.9), t(10.0), SnapUnit::Beat, t(10.0)).value;
        assert_eq!((r.a().secs(), r.b().secs()), (9.5, 10.0));
        // Song shorter than a bar: the whole song becomes the loop.
        let r = g.snap_loop(t(0.0), t(1.0), SnapUnit::Bar, t(1.5));
        assert!(r.warning.is_some());
        assert_eq!((r.value.a().secs(), r.value.b().secs()), (0.0, 1.5));
        // Non-dyadic BPM: the length is still a whole number of beats.
        let g2 = TempoGrid::new(123.45, t(0.37), 4).value;
        let r = g2.snap_loop(t(3.0), t(41.0), SnapUnit::Beat, t(60.0)).value;
        let beats = r.len_secs() / (60.0 / 123.45);
        assert!((beats - beats.round()).abs() < 1e-6, "{beats}");
        assert!(r.a().secs() >= 0.0 && r.b().secs() <= 60.0);
        let r = g
            .snap_loop(t(f64::NAN), t(1.0), SnapUnit::Beat, t(10.0))
            .value;
        assert!(r.a().secs() <= r.b().secs());
    }

    #[test]
    fn bars_of_three_and_negative_beats() {
        let g = TempoGrid::new(60.0, t(2.5), 3).value; // bar 3 s; lines at -0.5, 2.5
        let r = g.snap_loop(t(0.1), t(2.4), SnapUnit::Bar, t(30.0)).value;
        assert_eq!((r.a().secs(), r.b().secs()), (2.5, 5.5)); // line -0.5 is before 0
        let r = g.snap_loop(t(0.1), t(2.4), SnapUnit::Beat, t(30.0)).value;
        assert_eq!((r.a().secs(), r.b().secs()), (0.5, 2.5));
    }

    #[test]
    fn unit_nudges_and_limits() {
        let g = grid();
        let d = t(10.0);
        let r = g.snap_loop(t(3.0), t(5.0), SnapUnit::Bar, d).value;
        assert_eq!(g.nudge_a_units(r, -1, SnapUnit::Bar).a().secs(), 1.0);
        assert_eq!(g.nudge_a_units(r, -9, SnapUnit::Bar).a().secs(), 0.0);
        assert_eq!(g.nudge_a_units(r, 9, SnapUnit::Bar).a().secs(), 3.0); // b - 1 unit
        assert_eq!(g.nudge_b_units(r, 1, SnapUnit::Beat, d).b().secs(), 5.5);
        assert_eq!(g.nudge_b_units(r, 99, SnapUnit::Bar, d).b().secs(), 10.0);
        assert_eq!(g.nudge_b_units(r, -9, SnapUnit::Bar, d).b().secs(), 5.0);
        let w = g.nudge_loop_units(r, 1, SnapUnit::Bar, d);
        assert_eq!((w.a().secs(), w.b().secs()), (5.0, 7.0));
        let w = g.nudge_loop_units(r, 99, SnapUnit::Bar, d);
        assert_eq!(w.b().secs(), 10.0);
        assert_eq!(w.len_secs(), 2.0);
        assert_eq!(g.nudge_loop_units(r, -99, SnapUnit::Bar, d).a().secs(), 0.0);
        assert_eq!(g.nudge_a_units(r, i32::MIN, SnapUnit::Bar).a().secs(), 0.0);
    }

    #[test]
    fn loop_from_warns_outside_1_to_64() {
        let g = grid();
        assert!(
            g.loop_from(t(1.0), 64, SnapUnit::Beat, t(100.0))
                .warning
                .is_none()
        );
        assert!(
            g.loop_from(t(1.0), 0, SnapUnit::Beat, t(100.0))
                .warning
                .is_some()
        );
        assert!(
            g.loop_from(t(1.0), 65, SnapUnit::Beat, t(100.0))
                .warning
                .is_some()
        );
    }
}
