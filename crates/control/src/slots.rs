// SPDX-License-Identifier: GPL-3.0-or-later
//! Saved loops by id, for the window's slot buttons (M3-15a; SPEC-LOOP-020 AC1, AC2, AC5).
//!
//! The terminal acts on the *active* saved loop (`W`, `X`); a button names its loop, so these
//! take an id. Each one marks the session changed (`aux.dirty`) and sets `msg`.

use crate::actions::View;

impl View {
    /// The name the save prompt starts with: `Loop n`, past every number in use.
    pub fn default_loop_name(&self) -> String {
        let n = self
            .session
            .loops
            .iter()
            .filter_map(|l| l.name.strip_prefix("Loop ")?.parse::<usize>().ok())
            .max()
            .unwrap_or(0);
        format!("Loop {}", n + 1)
    }

    /// The saved loop in slot 1..=9: its id and name.
    pub fn slot_loop(&self, slot: u8) -> Option<(&str, &str)> {
        let l = self.session.loops.iter().find(|l| l.slot == Some(slot))?;
        Some((&l.id, &l.name))
    }

    /// Saves the current loop under `name` (empty: the session's default), with the speed in
    /// effect, in the lowest free slot. It becomes the active loop.
    pub fn save_loop_named(&mut self, name: &str) {
        let name = name.trim();
        self.save_loop_key();
        if self.region.is_none() {
            return;
        }
        self.aux.dirty = true;
        let Some(id) = self.session.active_loop.clone() else {
            return;
        };
        if !name.is_empty() {
            match self.session.rename_loop(&id, name) {
                Ok(_) => self.msg = format!("saved \"{name}\""),
                Err(e) => self.msg = format!("saved, not renamed: {e}"),
            }
        }
        // Slots 1-9 are full: the loop is saved but has no button (rename or delete it in the
        // terminal player for now).
        if self
            .session
            .loops
            .iter()
            .any(|l| l.id == id && l.slot.is_none())
        {
            self.msg = "saved, but slots 1-9 are full: it has no button".into();
        }
    }

    /// Replaces a saved loop's A, B and speed with the current loop's.
    pub fn overwrite_loop(&mut self, id: &str) {
        let Some(r) = self.region else {
            self.msg = "no loop to save: set A and B first".into();
            return;
        };
        let (speed, beat_timed) = (self.speed.ratio(), self.snap_grid().is_some());
        let Some(l) = self.session.loops.iter_mut().find(|l| l.id == id) else {
            return;
        };
        (l.a, l.b, l.speed_override, l.beat_timed) =
            (r.a().secs(), r.b().secs(), Some(speed), beat_timed);
        self.msg = format!("loop \"{}\" replaced", l.name);
        self.session.active_loop = Some(id.to_owned());
        self.aux.dirty = true;
    }

    /// Renames a saved loop; a bad name keeps the old one.
    pub fn rename_loop_id(&mut self, id: &str, name: &str) {
        let name = name.trim();
        self.msg = match self.session.rename_loop(id, name) {
            Ok(true) => format!("loop renamed \"{name}\""),
            Ok(false) => return,
            Err(e) => format!("loop not renamed: {e}"),
        };
        self.aux.dirty = true;
    }

    /// Deletes a saved loop; the temporary A-B loop stays.
    pub fn delete_loop_id(&mut self, id: &str) {
        let name = self
            .session
            .loops
            .iter()
            .find(|l| l.id == id)
            .map(|l| l.name.clone());
        if self.session.delete_loop(id) {
            // The terminal player's wording.
            self.msg = format!("deleted loop \"{}\"", name.unwrap_or_default());
            self.aux.dirty = true;
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use slowdown_types::{Pitch, Speed};

    fn view_with_loop() -> View {
        let mut v = crate::new_view(
            slowdown_session::Session::default(),
            Speed::NORMAL,
            Pitch::default(),
        );
        v.duration = 30.0;
        let c = v.set_region(2.0, 6.0);
        v.note_sent(&c);
        v
    }

    #[test]
    fn save_names_and_slots_the_loop() {
        let mut v = view_with_loop();
        assert_eq!(v.default_loop_name(), "Loop 1");
        v.save_loop_named("Intro riff");
        assert_eq!(v.slot_loop(1).map(|s| s.1), Some("Intro riff"));
        assert!(v.aux.dirty);
        v.save_loop_named("");
        assert_eq!(v.slot_loop(2).map(|s| s.1), Some("Loop 1"));
        assert_eq!(v.default_loop_name(), "Loop 2");
    }

    #[test]
    fn save_without_a_loop_does_nothing() {
        let mut v = crate::new_view(
            slowdown_session::Session::default(),
            Speed::NORMAL,
            Pitch::default(),
        );
        v.save_loop_named("x");
        assert!(v.session.loops.is_empty());
        assert!(v.msg.contains("no loop"));
        assert!(!v.aux.dirty, "nothing changed: no autosave");
    }

    #[test]
    fn rename_overwrite_delete_by_id() {
        let mut v = view_with_loop();
        v.save_loop_named("A");
        let id = v.slot_loop(1).unwrap().0.to_owned();
        v.aux.dirty = false;
        v.rename_loop_id(&id, " Bridge ");
        assert_eq!(v.slot_loop(1).map(|s| s.1), Some("Bridge"));
        assert!(v.aux.dirty);
        let c = v.set_region(10.0, 12.0);
        v.note_sent(&c);
        v.overwrite_loop(&id);
        let l = &v.session.loops[0];
        assert_eq!((l.a, l.b), (10.0, 12.0));
        v.delete_loop_id(&id);
        assert!(v.session.loops.is_empty());
        assert!(v.region.is_some(), "the temporary loop stays");
    }
}
