// SPDX-License-Identifier: GPL-3.0-or-later
//! Loop editing by mouse (SPEC-GUI-010, SPEC-LOOP-001, SPEC-LOOP-031 AC1): pure methods on
//! `View`, so a drag leaves the same loop state as the `[` and `]` keys and
//! `[` after a dragged loop starts a new loop (SPEC-LOOP-001 AC2). Frontends call
//! `note_sent` for every command returned.

use lento_engine::Command;
use lento_types::Time;

use crate::actions::View;

/// The loop `(a, b)` extended to `t` (Shift+drag): past an edge moves that edge, inside
/// moves the nearer one. The GUI previews with this; [`View::extend_loop`] commits it.
pub fn extended_region((a, b): (f64, f64), t: f64) -> (f64, f64) {
    if moves_a((a, b), t) {
        (t.min(b), t.max(b))
    } else {
        (a.min(t), a.max(t))
    }
}

/// Whether extending `(a, b)` to `t` moves A (else B).
fn moves_a((a, b): (f64, f64), t: f64) -> bool {
    t < a || (t <= b && t - a < b - t)
}

impl View {
    fn clamp_time(&self, t: f64) -> f64 {
        if self.duration > 0.0 {
            t.clamp(0.0, self.duration)
        } else {
            t.max(0.0)
        }
    }

    /// A time clamped to the song (any time while the duration is unknown), snapped to the
    /// tempo grid unless `free` (Ctrl held) or there is no grid.
    fn mouse_time(&self, t: f64, free: bool) -> f64 {
        let t = self.clamp_time(t);
        match self.snap_grid().filter(|_| !free) {
            Some((g, u)) => g.snap(Time::from_secs(t), u).secs(),
            None => t,
        }
    }

    /// Click on the waveform: seek only (SPEC-GUI-010 AC2).
    pub fn click_seek(&mut self, t: f64) -> Vec<Command> {
        let t = self.mouse_time(t, true);
        self.pos = t;
        vec![Command::Seek {
            pos: Time::from_secs(t),
        }]
    }

    /// Drag from `p` to `q`: a new loop, looping on, play from A (SPEC-GUI-010 AC1). The
    /// edges snap to the grid when there is one, unless `free`.
    pub fn drag_loop(&mut self, p: f64, q: f64, free: bool) -> Vec<Command> {
        let (p, q) = (self.clamp_time(p), self.clamp_time(q));
        let set = match self.snap_grid().filter(|_| !free) {
            // A whole number of snap units, at least one beat (SPEC-LOOP-031 AC2).
            Some((g, u)) => {
                let r = g
                    .snap_loop(Time::from_secs(p), Time::from_secs(q), u, self.dur())
                    .value;
                self.set_region(r.a().secs(), r.b().secs())
            }
            None => self.set_region(p.min(q), p.max(q)),
        };
        vec![set, Command::PlayFromA]
    }

    /// Moves the A flag (`is_a`) or the B flag to `t`, keeping the other edge. Dragging a
    /// flag past the other swaps them. No loop: nothing.
    pub fn drag_flag(&mut self, is_a: bool, t: f64, free: bool) -> Vec<Command> {
        let Some(r) = self.region else {
            return vec![];
        };
        let t = self.mouse_time(t, free);
        let other = if is_a { r.b() } else { r.a() }.secs();
        vec![self.edit_region(t.min(other), t.max(other))]
    }

    /// Shift+drag: extends the loop to `t`: past an edge moves that edge, inside moves the
    /// nearer one. No loop: nothing.
    pub fn extend_loop(&mut self, t: f64, free: bool) -> Vec<Command> {
        let Some(r) = self.region else {
            return vec![];
        };
        self.drag_flag(moves_a((r.a().secs(), r.b().secs()), t), t, free)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use lento_engine::{Params, PlayState};
    use lento_types::{TempoGrid, Time};

    use super::*;

    fn view(duration: f64) -> View {
        let p = Params::default();
        View {
            state: PlayState::Paused,
            pos: 0.0,
            duration,
            speed: p.speed,
            pitch: p.pitch,
            a: None,
            b: None,
            region: None,
            looping: false,
            session: Default::default(),
            msg: String::new(),
            aux: Default::default(),
        }
    }

    fn ab(v: &View) -> (f64, f64) {
        let r = v.region.unwrap();
        (r.a().secs(), r.b().secs())
    }

    #[test]
    fn drag_either_way_sets_the_loop_and_plays_from_a() {
        let mut v = view(60.0);
        let c = v.drag_loop(8.0, 3.0, false);
        assert_eq!(ab(&v), (3.0, 8.0));
        assert!(v.looping);
        assert!(matches!(c[..], [_, Command::PlayFromA]));
    }

    #[test]
    fn drag_past_the_song_end_is_clamped() {
        let mut v = view(10.0);
        v.drag_loop(7.0, 25.0, false);
        assert_eq!(ab(&v), (7.0, 10.0));
    }

    #[test]
    fn drag_snaps_to_the_grid_unless_free() {
        let mut v = view(60.0);
        v.aux.grid = Some(TempoGrid::new(120.0, Time::ZERO, 4).value); // beats every 0.5 s
        v.aux.snap_on = true;
        v.drag_loop(1.1, 2.9, false);
        assert_eq!(ab(&v), (1.0, 3.0));
        // A tiny drag still makes at least one beat (SPEC-LOOP-031 AC2).
        v.drag_loop(4.1, 4.2, false);
        let (a, b) = ab(&v);
        assert!((b - a - 0.5).abs() < 1e-9, "{a}..{b}");
        v.drag_loop(1.1, 2.9, true);
        assert_eq!(ab(&v), (1.1, 2.9));
    }

    #[test]
    fn flag_drag_past_the_other_swaps_and_needs_a_loop() {
        let mut v = view(60.0);
        assert!(v.drag_flag(true, 5.0, false).is_empty());
        v.drag_loop(2.0, 4.0, false);
        v.drag_flag(true, 6.0, false);
        assert_eq!(ab(&v), (4.0, 6.0));
    }

    #[test]
    fn extend_moves_the_outer_or_nearer_edge() {
        assert_eq!(extended_region((2.0, 4.0), 1.0), (1.0, 4.0));
        assert_eq!(extended_region((2.0, 4.0), 5.0), (2.0, 5.0));
        assert_eq!(extended_region((2.0, 4.0), 2.5), (2.5, 4.0));
        assert_eq!(extended_region((2.0, 4.0), 3.5), (2.0, 3.5));
        let mut v = view(60.0);
        assert!(v.extend_loop(5.0, false).is_empty());
        v.drag_loop(2.0, 4.0, false);
        v.extend_loop(3.5, false);
        assert_eq!(ab(&v), extended_region((2.0, 4.0), 3.5));
    }

    #[test]
    fn click_seeks_without_snapping() {
        let mut v = view(60.0);
        v.aux.grid = Some(TempoGrid::new(120.0, Time::ZERO, 4).value);
        v.aux.snap_on = true;
        let c = v.click_seek(1.1);
        assert_eq!(v.pos, 1.1);
        assert!(matches!(c[..], [Command::Seek { .. }]));
        assert!(v.region.is_none());
    }

    /// SPEC-GUI-010 AC9: moving or resizing a loop keeps looping as it was; a new loop
    /// turns it on.
    #[test]
    fn editing_a_loop_keeps_looping_off() {
        let mut v = view(100.0);
        let _ = v.drag_loop(10.0, 20.0, true);
        assert!(v.looping, "a new loop turns looping on");
        v.looping = false;
        let c = v.drag_flag(true, 12.0, true);
        assert!(matches!(c[..], [Command::SetLoopRegion(_)]), "{c:?}");
        assert_eq!((ab(&v), v.looping), ((12.0, 20.0), false));
        let c = v.extend_loop(30.0, true);
        assert!(matches!(c[..], [Command::SetLoopRegion(_)]), "{c:?}");
        assert_eq!((ab(&v), v.looping), ((12.0, 30.0), false));
        let _ = v.scale_loop(0.5);
        let _ = v.reset_loop_start();
        assert_eq!((ab(&v), v.looping), ((0.0, 21.0), false));
        v.note_sent(&c[0]);
        assert_eq!(v.aux.hold_loop.map(|h| h.1), Some(false));
        v.looping = true;
        let _ = v.drag_flag(false, 50.0, true);
        assert_eq!((ab(&v), v.looping), ((0.0, 50.0), true));
        let _ = v.drag_loop(60.0, 70.0, true);
        assert!(v.looping);
    }
}
