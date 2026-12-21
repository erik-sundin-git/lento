// SPDX-License-Identifier: GPL-3.0-or-later
//! Loop editing helpers (M4-16b; SPEC-LOOP-004 AC1, AC2, AC4, SPEC-LOOP-003 AC5, SPEC-GUI-010
//! AC5): shift by the loop's length, reset to the song's start or end, the 0.5 s audition after
//! a nudge, and snapping an edge to markers and zero crossings. Halve and double are
//! `View::scale_loop` (`Action::HalveLoop`/`DoubleLoop`).

use lento_engine::{Command, PlayState};
use lento_types::Time;

use crate::actions::View;

/// How long the audition plays (SPEC-LOOP-003 AC5).
pub const AUDITION_SECS: f64 = 0.5;

impl View {
    /// Moves the loop forward or back by its own length; the length stays and the song's
    /// ends stop it (SPEC-LOOP-004 AC2).
    pub fn shift_loop(&mut self, forward: bool) -> Vec<Command> {
        let Some(len) = self.region.map(|r| r.len_secs()) else {
            self.msg = tr!("msg-no-loop");
            return vec![];
        };
        self.move_loop(&format!("{}s", if forward { len } else { -len }))
    }

    /// A to the song's start, B stays (SPEC-LOOP-004 AC4).
    pub fn reset_loop_start(&mut self) -> Vec<Command> {
        let Some(r) = self.region else {
            self.msg = tr!("msg-no-loop");
            return vec![];
        };
        vec![self.edit_region(0.0, r.b().secs())]
    }

    /// B to the song's end, A stays (SPEC-LOOP-004 AC4).
    pub fn reset_loop_end(&mut self) -> Vec<Command> {
        match self.region {
            Some(r) if self.duration > 0.0 => vec![self.edit_region(r.a().secs(), self.duration)],
            _ => {
                self.msg = tr!("msg-no-loop");
                vec![]
            }
        }
    }

    /// Whether a tempo grid is snapping the edges (then markers and zero crossings are not).
    pub fn grid_snaps(&self) -> bool {
        self.snap_grid().is_some()
    }

    /// An edge dragged to `t`: the nearest marker within `tol` seconds, else the nearest zero
    /// crossing of `window` (mono samples from `t0` at `rate`), else `t` (SPEC-GUI-010 AC5).
    pub fn snap_edge(&self, t: f64, tol: f64, window: Option<(&[f32], f64, f64)>) -> f64 {
        let marker = (self.session.markers.iter())
            .map(|m| m.t)
            .filter(|m| (m - t).abs() <= tol)
            .min_by(|x, y| (x - t).abs().total_cmp(&(y - t).abs()));
        marker
            .or_else(|| window.and_then(|(w, t0, rate)| zero_crossing(w, t0, rate, t, tol)))
            .unwrap_or(t)
    }
}

/// The time of the sample pair nearest `t` (within `tol`) where `window` (mono, starting at
/// `t0`, at `rate`) changes sign or touches zero.
pub fn zero_crossing(window: &[f32], t0: f64, rate: f64, t: f64, tol: f64) -> Option<f64> {
    let at = |i: usize| t0 + i as f64 / rate;
    (1..window.len())
        .filter(|&i| {
            window[i - 1] <= 0.0 && window[i] > 0.0 || window[i - 1] >= 0.0 && window[i] < 0.0
        })
        .map(at)
        .filter(|c| (c - t).abs() <= tol)
        .min_by(|x, y| (x - t).abs().total_cmp(&(y - t).abs()))
}

/// The edge a nudge moved: A, B, or A for a whole-loop move (SPEC-LOOP-003 AC5).
pub fn moved_point(before: Option<(f64, f64)>, after: Option<(f64, f64)>) -> Option<f64> {
    let ((a0, b0), (a1, b1)) = (before?, after?);
    if (a0, b0) == (a1, b1) {
        None
    } else if a0 != a1 {
        Some(a1)
    } else {
        Some(b1)
    }
}

/// The short audition after a nudge: seek a quarter second before the moved point, play,
/// and after [`AUDITION_SECS`] pause and go back to where the playhead was. Nothing happens
/// while playing (the loop is already audible) or when switched off.
#[derive(Debug, Clone)]
pub struct Audition {
    /// The setting (SPEC-LOOP-003 AC5: default on in the GUI).
    pub enabled: bool,
    /// When it ends (`View::aux.clock`) and where to return.
    active: Option<(f64, f64)>,
}

impl Default for Audition {
    fn default() -> Self {
        Self {
            enabled: true,
            active: None,
        }
    }
}

impl Audition {
    pub fn running(&self) -> bool {
        self.active.is_some()
    }

    /// Starts around `point`; the commands to send.
    pub fn start(&mut self, v: &mut View, point: f64) -> Vec<Command> {
        if !self.enabled || v.state == PlayState::Playing || v.state == PlayState::Empty {
            return vec![];
        }
        let back = self.active.map_or(v.pos, |(_, back)| back);
        self.active = Some((v.aux.clock + AUDITION_SECS, back));
        let from = (point - AUDITION_SECS / 2.0).max(0.0);
        vec![
            Command::Seek {
                pos: Time::from_secs(from),
            },
            Command::Play,
        ]
    }

    /// Call every frame: at the end, pauses and returns the playhead.
    pub fn tick(&mut self, v: &mut View) -> Vec<Command> {
        match self.active {
            Some((end, back)) if v.aux.clock >= end => {
                self.active = None;
                v.pos = back;
                vec![
                    Command::Pause,
                    Command::Seek {
                        pos: Time::from_secs(back),
                    },
                ]
            }
            _ => vec![],
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use lento_types::{Pitch, Speed};

    fn view() -> View {
        let mut v = crate::new_view(Default::default(), Speed::NORMAL, Pitch::default());
        v.duration = 30.0;
        v.state = PlayState::Paused;
        v
    }

    fn ab(v: &View) -> (f64, f64) {
        let r = v.region.unwrap();
        (r.a().secs(), r.b().secs())
    }

    #[test]
    fn halve_and_double_move_b_and_doubling_stops_at_the_song_end() {
        let mut v = view();
        v.set_region(10.0, 18.0);
        v.scale_loop(0.5);
        assert_eq!(ab(&v), (10.0, 14.0));
        for _ in 0..3 {
            v.scale_loop(2.0);
        }
        assert_eq!(ab(&v), (10.0, 30.0), "B stops at the end");
    }

    #[test]
    fn shift_keeps_the_length_and_stops_at_the_ends() {
        let mut v = view();
        v.set_region(10.0, 14.0);
        v.shift_loop(true);
        assert_eq!(ab(&v), (14.0, 18.0));
        v.shift_loop(false);
        v.shift_loop(false);
        assert_eq!(ab(&v), (6.0, 10.0));
        v.shift_loop(false);
        assert_eq!(ab(&v), (2.0, 6.0));
        v.shift_loop(false);
        assert_eq!(ab(&v), (0.0, 4.0), "clamped at 0, length 4 s");
        v.set_region(24.0, 29.0);
        v.shift_loop(true);
        assert_eq!(ab(&v), (25.0, 30.0));
        assert!(view().shift_loop(true).is_empty());
    }

    #[test]
    fn reset_to_start_and_end() {
        let mut v = view();
        v.set_region(10.0, 14.0);
        v.reset_loop_start();
        assert_eq!(ab(&v), (0.0, 14.0));
        v.reset_loop_end();
        assert_eq!(ab(&v), (0.0, 30.0));
    }

    #[test]
    fn audition_plays_half_a_second_then_returns() {
        let mut v = view();
        v.pos = 3.0;
        let mut a = Audition::default();
        v.aux.clock = 100.0;
        let c = a.start(&mut v, 12.0);
        assert!(
            matches!(c[..], [Command::Seek { pos }, Command::Play] if (pos.secs() - 11.75).abs() < 1e-9)
        );
        v.aux.clock = 100.49;
        assert!(a.tick(&mut v).is_empty() && a.running());
        v.aux.clock = 100.5;
        let c = a.tick(&mut v);
        assert!(matches!(c[..], [Command::Pause, Command::Seek { pos }] if pos.secs() == 3.0));
        assert!(!a.running());
        // Off, or already playing: nothing.
        a.enabled = false;
        assert!(a.start(&mut v, 12.0).is_empty());
        a.enabled = true;
        v.state = PlayState::Playing;
        assert!(a.start(&mut v, 12.0).is_empty());
    }

    #[test]
    fn moved_point_names_the_nudged_edge() {
        let (a, b) = (Some((4.0, 8.0)), |x, y| Some((x, y)));
        assert_eq!(moved_point(a, b(4.01, 8.0)), Some(4.01));
        assert_eq!(moved_point(a, b(4.0, 7.9)), Some(7.9));
        assert_eq!(moved_point(a, b(4.5, 8.5)), Some(4.5));
        assert_eq!(moved_point(a, a), None);
        assert_eq!(moved_point(None, a), None);
    }

    #[test]
    fn edges_snap_to_markers_then_zero_crossings() {
        let mut v = view();
        v.session.add_marker(10.0, 30.0, None);
        assert_eq!(v.snap_edge(10.02, 0.05, None), 10.0);
        assert_eq!(v.snap_edge(10.2, 0.05, None), 10.2);
        // 8 samples per second: the sign changes between samples 2 and 3 (t = 0.375).
        let w = [0.5, 0.25, 0.1, -0.2, -0.5, -0.1, 0.3];
        assert_eq!(zero_crossing(&w, 0.0, 8.0, 0.4, 0.2), Some(0.375));
        assert_eq!(v.snap_edge(0.4, 0.2, Some((&w, 0.0, 8.0))), 0.375);
        assert_eq!(zero_crossing(&w, 0.0, 8.0, 0.4, 0.01), None);
        // A marker wins over a nearer zero crossing.
        v.session.add_marker(0.5, 30.0, None);
        assert_eq!(v.snap_edge(0.4, 0.2, Some((&w, 0.0, 8.0))), 0.5);
    }
}
