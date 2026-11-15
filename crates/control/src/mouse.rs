// SPDX-License-Identifier: GPL-3.0-or-later
//! Loop editing by mouse (SPEC-GUI-010, SPEC-LOOP-001, SPEC-LOOP-031 AC1): pure methods on
//! `View`, so a drag leaves the same loop state as the `[` and `]` keys and
//! `[` after a dragged loop starts a new loop (SPEC-LOOP-001 AC2). Frontends call
//! `note_sent` for every command returned.

use slowdown_engine::Command;
use slowdown_types::Time;

use crate::actions::View;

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
        vec![self.set_region(t.min(other), t.max(other))]
    }

    /// Shift+drag: extends the loop to `t`: past an edge moves that edge, inside moves the
    /// nearer one. No loop: nothing.
    pub fn extend_loop(&mut self, t: f64, free: bool) -> Vec<Command> {
        let Some(r) = self.region else {
            return vec![];
        };
        let (a, b) = (r.a().secs(), r.b().secs());
        let is_a = t < a || (t <= b && t - a < b - t);
        self.drag_flag(is_a, t, free)
    }
}
