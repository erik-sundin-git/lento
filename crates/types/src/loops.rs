// SPDX-License-Identifier: GPL-3.0-or-later
//! A-B loop regions and markers (`SPEC-LOOP-001`, `SPEC-LOOP-003`, `SPEC-MARK-001`).
//! All times are seconds of the original song.

use crate::{Clamped, RangeWarning, Time};

/// Shortest allowed loop, in seconds (`SPEC-LOOP-001` AC3).
pub const MIN_LOOP_SECS: f64 = 0.05;

/// An A-B loop with `0 <= a`, `b <= duration` and `b - a >= 50 ms`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LoopRegion {
    a: Time,
    b: Time,
}

impl LoopRegion {
    /// Builds a loop from already-checked times for other modules of this crate
    /// (snapping). Clamps A to `>= 0` and B to `<= duration` against float drift;
    /// callers guarantee `b - a` is at least one snap unit or the whole song.
    pub(crate) fn from_checked(a: f64, b: f64, duration: Option<f64>) -> LoopRegion {
        let a = a.max(0.0);
        let b = duration.map_or(b, |d| b.min(d)).max(a);
        LoopRegion {
            a: Time::from_secs(a),
            b: Time::from_secs(b),
        }
    }

    /// Builds a loop from two points in any order. Swaps so A < B, clamps to
    /// `[0, duration]`, and extends a too-short loop at B; if B would pass
    /// the end, A moves back instead (`SPEC-LOOP-001` AC2, AC3).
    /// A plain swap gives no warning; clamping or extending does.
    pub fn new(p: Time, q: Time, duration: Time) -> Clamped<LoopRegion> {
        let dur = duration.secs().max(0.0);
        let (lo, hi) = (p.secs().min(q.secs()), p.secs().max(q.secs()));
        let mut a = lo.clamp(0.0, dur);
        let mut b = hi.clamp(0.0, dur);
        if b - a < MIN_LOOP_SECS {
            b = a + MIN_LOOP_SECS;
            if b > dur {
                b = dur;
                a = (dur - MIN_LOOP_SECS).max(0.0);
            }
        }
        let warning = ((lo, hi) != (a, b)).then(|| RangeWarning {
            what: "loop",
            requested: format!("{lo:.3}-{hi:.3} s"),
            used: format!("{a:.3}-{b:.3} s"),
        });
        Clamped {
            value: LoopRegion {
                a: Time::from_secs(a),
                b: Time::from_secs(b),
            },
            warning,
        }
    }

    /// Loop start.
    pub fn a(&self) -> Time {
        self.a
    }

    /// Loop end.
    pub fn b(&self) -> Time {
        self.b
    }

    /// `b - a` in seconds.
    pub fn len_secs(&self) -> f64 {
        self.b.secs() - self.a.secs()
    }

    /// Moves A to `t`; if `t` is after B the points swap.
    pub fn set_a(&self, t: Time, duration: Time) -> Clamped<LoopRegion> {
        LoopRegion::new(t, self.b, duration)
    }

    /// Moves B to `t`; if `t` is before A the points swap.
    pub fn set_b(&self, t: Time, duration: Time) -> Clamped<LoopRegion> {
        LoopRegion::new(self.a, t, duration)
    }

    /// Nudges A by `delta` seconds, stopping at 0 and at `b - 50 ms` (`SPEC-LOOP-003` AC3).
    /// A non-finite `delta` leaves the loop unchanged.
    pub fn nudge_a(&self, delta: f64) -> LoopRegion {
        if !delta.is_finite() {
            return *self;
        }
        let hi = (self.b.secs() - MIN_LOOP_SECS).max(0.0);
        let a = (self.a.secs() + delta).max(0.0).min(hi);
        LoopRegion {
            a: Time::from_secs(a),
            b: self.b,
        }
    }

    /// Nudges B by `delta` seconds, stopping at `a + 50 ms` and the song end.
    /// A non-finite `delta` leaves the loop unchanged.
    pub fn nudge_b(&self, delta: f64, duration: Time) -> LoopRegion {
        if !delta.is_finite() {
            return *self;
        }
        let lo = self.a.secs() + MIN_LOOP_SECS;
        let b = (self.b.secs() + delta)
            .min(duration.secs())
            .max(lo.min(self.b.secs()));
        LoopRegion {
            a: self.a,
            b: Time::from_secs(b),
        }
    }

    /// Moves the whole loop, keeping its length exactly (`SPEC-LOOP-003` AC2);
    /// stops at 0 and the song end.
    /// A non-finite `delta` leaves the loop unchanged.
    pub fn nudge_whole(&self, delta: f64, duration: Time) -> LoopRegion {
        if !delta.is_finite() {
            return *self;
        }
        let len = self.len_secs();
        let a = (self.a.secs() + delta).clamp(0.0, (duration.secs() - len).max(0.0));
        LoopRegion {
            a: Time::from_secs(a),
            b: Time::from_secs(a + len),
        }
    }
}

/// A named point in the song (`SPEC-MARK-001`). Markers are kept sorted by
/// time by their owner; two within 1 ms are allowed.
#[derive(Debug, Clone, PartialEq)]
pub struct Marker {
    /// Position in source time.
    pub time: Time,
    /// Display label; default is `"Marker N"`.
    pub label: String,
    /// Optional colour as `0xRRGGBB`.
    pub color: Option<u32>,
}

impl Marker {
    /// A marker with the default label `"Marker {number}"` (1-based).
    pub fn new(time: Time, number: usize) -> Marker {
        Marker {
            time,
            label: format!("Marker {number}"),
            color: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn t(s: f64) -> Time {
        Time::from_secs(s)
    }

    #[test]
    fn swaps_so_a_before_b() {
        let r = LoopRegion::new(t(20.0), t(10.0), t(100.0));
        assert_eq!((r.value.a().secs(), r.value.b().secs()), (10.0, 20.0));
        assert!(r.warning.is_none());
        let r = LoopRegion::new(t(10.0), t(20.0), t(100.0))
            .value
            .set_a(t(30.0), t(100.0));
        assert_eq!((r.value.a().secs(), r.value.b().secs()), (20.0, 30.0));
    }

    #[test]
    fn short_loop_extends_at_b_or_moves_a_at_end() {
        let r = LoopRegion::new(t(10.0), t(10.01), t(100.0)).value;
        assert!((r.len_secs() - 0.05).abs() < 1e-12 && r.a().secs() == 10.0);
        let r = LoopRegion::new(t(99.99), t(99.995), t(100.0));
        assert_eq!(r.value.b().secs(), 100.0);
        assert!((r.value.a().secs() - 99.95).abs() < 1e-9);
        assert!(r.warning.is_some());
    }

    #[test]
    fn nudges_respect_limits_and_keep_length() {
        let r = LoopRegion::new(t(1.0), t(3.0), t(100.0)).value;
        assert_eq!(r.nudge_a(-5.0).a().secs(), 0.0);
        assert!((r.nudge_a(5.0).a().secs() - 2.95).abs() < 1e-12);
        assert_eq!(r.nudge_b(500.0, t(100.0)).b().secs(), 100.0);
        assert!((r.nudge_b(-5.0, t(100.0)).b().secs() - 1.05).abs() < 1e-12);
        for i in 0..200 {
            let n = r.nudge_whole(-50.0 + f64::from(i) * 0.7, t(100.0));
            assert!((n.len_secs() - 2.0).abs() < 1e-9);
            assert!(n.a().secs() >= 0.0 && n.b().secs() <= 100.0);
        }
        assert_eq!(r.nudge_whole(-9.0, t(100.0)).a().secs(), 0.0);
        assert_eq!(r.nudge_whole(900.0, t(100.0)).b().secs(), 100.0);
    }

    #[test]
    fn marker_default_label() {
        assert_eq!(Marker::new(t(1.0), 3).label, "Marker 3");
    }

    #[test]
    fn nudges_never_panic_on_degenerate_loops() {
        // Song shorter than 50 ms: the loop is the whole song.
        let short = LoopRegion::new(t(0.0), t(0.01), t(0.02)).value;
        let n = short.nudge_a(0.1);
        assert!(n.a().secs() <= n.b().secs());
        let n = short.nudge_b(-0.1, t(0.02));
        assert!(n.b().secs() <= 0.02 && n.a().secs() <= n.b().secs());
        // Song reloaded shorter than A + 50 ms.
        let l = LoopRegion::new(t(10.0), t(12.0), t(20.0)).value;
        let n = l.nudge_b(0.5, t(10.02));
        assert!(n.b().secs() <= 12.0);
        for d in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(l.nudge_a(d), l);
            assert_eq!(l.nudge_b(d, t(20.0)), l);
            assert_eq!(l.nudge_whole(d, t(20.0)), l);
        }
    }
}
