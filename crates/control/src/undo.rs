// SPDX-License-Identifier: GPL-3.0-or-later
//! Undo and redo of the loop's A and B (M4-16b; SPEC-LOOP-004 AC3): at least 50 steps per
//! song, not saved across sessions.
//!
//! The frontend calls [`Undo::observe`] once per frame: any change of the loop that did not
//! come from undo or redo becomes one step, whichever key, button or drag made it. So
//! nothing else needs a hook, and typed times, nudges, halving and mouse drags all count.

use std::collections::VecDeque;

use lento_engine::Command;

use crate::actions::View;

/// The most steps kept.
pub const DEPTH: usize = 50;

/// A loop as `(a, b)`; `None` is no loop.
type Ab = Option<(f64, f64)>;

fn ab(v: &View) -> Ab {
    v.region.map(|r| (r.a().secs(), r.b().secs()))
}

/// The undo and redo stacks of one song.
#[derive(Debug, Default)]
pub struct Undo {
    last: Ab,
    primed: bool,
    song: u64,
    past: VecDeque<Ab>,
    future: Vec<Ab>,
}

impl Undo {
    pub fn new() -> Self {
        Self::default()
    }

    /// Notes the loop as it is now. `song` is the engine's song number: a new song starts
    /// with empty stacks.
    pub fn observe(&mut self, v: &View, song: u64) {
        let now = ab(v);
        if !self.primed || song != self.song {
            *self = Self {
                last: now,
                primed: true,
                song,
                ..Self::default()
            };
        } else if now != self.last {
            self.past.push_back(self.last);
            if self.past.len() > DEPTH {
                self.past.pop_front();
            }
            self.future.clear();
            self.last = now;
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    /// Steps back; the commands to send.
    pub fn undo(&mut self, v: &mut View) -> Vec<Command> {
        let Some(prev) = self.past.pop_back() else {
            v.msg = tr!("msg-nothing-to-undo");
            return vec![];
        };
        self.future.push(self.last);
        self.go(v, prev)
    }

    /// Steps forward again.
    pub fn redo(&mut self, v: &mut View) -> Vec<Command> {
        let Some(next) = self.future.pop() else {
            v.msg = tr!("msg-nothing-to-redo");
            return vec![];
        };
        self.past.push_back(self.last);
        self.go(v, next)
    }

    fn go(&mut self, v: &mut View, to: Ab) -> Vec<Command> {
        self.last = to;
        v.aux.dirty = true;
        match to {
            Some((a, b)) => vec![v.edit_region(a, b)],
            None => {
                (v.a, v.b, v.region, v.looping) = (None, None, None, false);
                vec![Command::SetLoop(None)]
            }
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
        v.duration = 100.0;
        v
    }

    fn set(v: &mut View, u: &mut Undo, a: f64, b: f64) {
        let c = v.set_region(a, b);
        v.note_sent(&c);
        u.observe(v, 1);
    }

    fn now(v: &View) -> Ab {
        ab(v)
    }

    #[test]
    fn fifty_steps_back_and_forward() {
        let (mut v, mut u) = (view(), Undo::new());
        u.observe(&v, 1);
        for i in 0..60 {
            set(&mut v, &mut u, 1.0 + f64::from(i), 20.0 + f64::from(i));
        }
        // 60 steps recorded, 50 kept: the oldest ten (incl. "no loop") are gone.
        let mut n = 0;
        while u.can_undo() {
            let c = u.undo(&mut v);
            v.note_sent(&c[0]);
            n += 1;
        }
        assert_eq!(n, DEPTH);
        assert_eq!(now(&v), Some((10.0, 29.0)));
        while u.can_redo() {
            let c = u.redo(&mut v);
            v.note_sent(&c[0]);
        }
        assert_eq!(now(&v), Some((60.0, 79.0)));
        // Undo and redo themselves are not new steps.
        u.observe(&v, 1);
        assert!(!u.can_redo() && u.can_undo());
    }

    #[test]
    fn a_new_change_drops_the_redo_steps_and_a_new_song_clears_all() {
        let (mut v, mut u) = (view(), Undo::new());
        u.observe(&v, 1);
        set(&mut v, &mut u, 1.0, 5.0);
        set(&mut v, &mut u, 2.0, 6.0);
        u.undo(&mut v);
        assert!(u.can_redo());
        set(&mut v, &mut u, 3.0, 7.0);
        assert!(!u.can_redo());
        u.observe(&v, 2);
        assert!(!u.can_undo());
    }

    #[test]
    fn undo_can_remove_a_loop_again() {
        let (mut v, mut u) = (view(), Undo::new());
        u.observe(&v, 1);
        set(&mut v, &mut u, 4.0, 8.0);
        let c = u.undo(&mut v);
        assert!(matches!(c[..], [Command::SetLoop(None)]));
        assert!(v.region.is_none() && !v.looping);
        u.redo(&mut v);
        assert_eq!(now(&v), Some((4.0, 8.0)));
        assert!(
            Undo::new().undo(&mut view()).is_empty(),
            "empty stack: nothing"
        );
    }
}
