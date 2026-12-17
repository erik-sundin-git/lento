// SPDX-License-Identifier: GPL-3.0-or-later
//! The Loops & Markers drawer's model (M4-16a; SPEC-GUI-013 AC4, SPEC-MARK-002 AC3,
//! SPEC-GUI-010 AC6, SPEC-LOOP-020 AC7): rows for the lists, typed A/B edits, a loop between
//! markers, and loop-pack files. Pure methods on `View`; edits go through `session` ops and
//! mark the session changed (`aux.dirty`), so the autosave picks them up.

use std::path::Path;

use lento_engine::Command;
use lento_types::{LoopRegion, Time, TimeRef};

use crate::actions::View;
use crate::practice::Ctx;

/// A saved loop as the drawer lists it.
#[derive(Debug, Clone, PartialEq)]
pub struct LoopRow {
    pub id: String,
    pub name: String,
    pub a: f64,
    pub b: f64,
    pub slot: Option<u8>,
    /// The active saved loop.
    pub active: bool,
    /// Speed (ratio) the trainer last reached on this loop (SPEC-TRAIN-002 AC2).
    pub reached: Option<f64>,
    /// The highest speed (ratio) reached (SPEC-TRAIN-002 AC3).
    pub best: Option<f64>,
}

/// A marker as the drawer lists it, in time order.
#[derive(Debug, Clone, PartialEq)]
pub struct MarkerRow {
    pub id: String,
    /// 1-based position in time order (the `1`-`9` jump keys).
    pub number: usize,
    pub label: String,
    pub t: f64,
}

/// `85 %` for a speed ratio.
pub fn percent_text(ratio: f64) -> String {
    format!("{:.0} %", ratio * 100.0)
}

impl View {
    /// A typed time (`83`, `1:23.5`, `@3`, a marker name) in source seconds, for the drawer's
    /// fields. The error is the message for the status line.
    pub fn parse_time(&self, text: &str) -> Result<f64, String> {
        let ctx = Ctx {
            duration: Time::from_secs(self.duration),
            session: Some(&self.session),
        };
        TimeRef::parse(text.trim())
            .map_err(|e| e.to_string())?
            .resolve(&ctx)
            .map(|c| c.value.secs())
            .map_err(|e| e.to_string())
    }

    /// Typed A and B of a saved loop (`set_loop_times` with parsing); a bad text keeps both.
    pub fn set_loop_text(&mut self, id: &str, a: &str, b: &str) -> Vec<Command> {
        match (self.parse_time(a), self.parse_time(b)) {
            (Ok(a), Ok(b)) => self.set_loop_times(id, a, b),
            (Err(e), _) | (_, Err(e)) => {
                self.msg = e;
                vec![]
            }
        }
    }

    /// Saved loops in time order (A, then B).
    pub fn loop_rows(&self) -> Vec<LoopRow> {
        let active = self.session.active_loop.as_deref();
        let mut v: Vec<LoopRow> = (self.session.loops.iter())
            .map(|l| LoopRow {
                id: l.id.clone(),
                name: l.name.clone(),
                a: l.a,
                b: l.b,
                slot: l.slot,
                active: active == Some(l.id.as_str()),
                reached: l.trainer_reached,
                best: l.personal_best,
            })
            .collect();
        v.sort_by(|x, y| {
            (x.a, x.b)
                .partial_cmp(&(y.a, y.b))
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        v
    }

    /// Markers in time order, numbered from 1.
    pub fn marker_rows(&self) -> Vec<MarkerRow> {
        let mut v: Vec<_> = self.session.markers.iter().collect();
        v.sort_by(|x, y| x.t.total_cmp(&y.t));
        (v.into_iter().enumerate())
            .map(|(i, m)| MarkerRow {
                id: m.id.clone(),
                number: i + 1,
                label: m.label.clone(),
                t: m.t,
            })
            .collect()
    }

    /// Sets a saved loop's A and B (typed in the drawer). They are ordered and clamped to the
    /// song like any loop; the active loop's live region follows.
    pub fn set_loop_times(&mut self, id: &str, a: f64, b: f64) -> Vec<Command> {
        if !(a.is_finite() && b.is_finite()) {
            self.msg = tr!("msg-type-a-time-as-83-5");
            return vec![];
        }
        let r = LoopRegion::new(Time::from_secs(a), Time::from_secs(b), self.dur()).value;
        let Some(l) = self.session.loops.iter_mut().find(|l| l.id == id) else {
            return vec![];
        };
        (l.a, l.b) = (r.a().secs(), r.b().secs());
        self.aux.dirty = true;
        if self.session.active_loop.as_deref() == Some(id) && self.region.is_some() {
            return vec![self.set_region(r.a().secs(), r.b().secs())];
        }
        vec![]
    }

    /// A loop between two markers, either order (SPEC-MARK-002 AC3, SPEC-GUI-010 AC6); plays
    /// from A.
    pub fn loop_between_markers(&mut self, first: &str, second: &str) -> Vec<Command> {
        let t = |id: &str| {
            self.session
                .markers
                .iter()
                .find(|m| m.id == id)
                .map(|m| m.t)
        };
        let (Some(p), Some(q)) = (t(first), t(second)) else {
            self.msg = tr!("msg-marker-not-found");
            return vec![];
        };
        if (p - q).abs() < f64::EPSILON {
            self.msg = tr!("msg-pick-two-different-markers");
            return vec![];
        }
        self.msg = tr!("msg-loop-between-markers");
        vec![self.set_region(p.min(q), p.max(q)), Command::PlayFromA]
    }

    /// A loop from marker `id` to the next marker in time (SPEC-MARK-002 AC3).
    pub fn loop_from_marker(&mut self, id: &str) -> Vec<Command> {
        let rows = self.marker_rows();
        let next = rows
            .iter()
            .position(|m| m.id == id)
            .and_then(|i| rows.get(i + 1))
            .map(|m| m.id.clone());
        match next {
            Some(n) => self.loop_between_markers(id, &n),
            None => {
                self.msg = tr!("msg-no-marker-after-this-one");
                vec![]
            }
        }
    }

    /// Writes the song's loops and markers as a pack (SPEC-LOOP-020 AC7).
    pub fn export_loops_file(&mut self, path: &Path) -> Result<(), String> {
        std::fs::write(path, self.session.export_loops_json())
            .map_err(|e| format!("not exported: {e}"))?;
        self.msg = tr!("msg-exported-to", "path" => path.display());
        Ok(())
    }

    /// Adds the loops and markers of a pack file; returns `(loops, markers)` added.
    pub fn import_loops_file(&mut self, path: &Path) -> Result<(usize, usize), String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("not imported: {e}"))?;
        let (l, m) =
            (self.session.import_loops_json(&text)).map_err(|e| format!("not imported: {e}"))?;
        self.aux.dirty = true;
        self.msg = tr!("msg-imported", "loops" => l, "markers" => m);
        Ok((l, m))
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use lento_types::{Pitch, Speed};

    fn view() -> View {
        let mut v = crate::new_view(Default::default(), Speed::NORMAL, Pitch::default());
        v.duration = 60.0;
        v
    }

    fn ab(v: &View) -> (f64, f64) {
        let r = v.region.unwrap();
        (r.a().secs(), r.b().secs())
    }

    #[test]
    fn rows_are_in_time_order_with_best_and_progress() {
        let mut v = view();
        v.session.add_marker(20.0, 60.0, None);
        v.session.add_marker(5.0, 60.0, Some("Verse"));
        let c = v.set_region(10.0, 12.0);
        v.note_sent(&c);
        v.save_loop_named("Late");
        let c = v.set_region(1.0, 2.0);
        v.note_sent(&c);
        v.save_loop_named("Early");
        let id = v.session.loops[0].id.clone();
        v.session.loops[0].personal_best = Some(0.9);
        v.session.loops[0].trainer_reached = Some(0.85);
        let rows = v.loop_rows();
        assert_eq!(rows[0].name, "Early");
        assert_eq!(rows[1].id, id);
        assert_eq!((rows[1].reached, rows[1].best), (Some(0.85), Some(0.9)));
        assert_eq!(percent_text(0.85), "85 %");
        let m = v.marker_rows();
        assert_eq!((m[0].number, m[0].label.as_str()), (1, "Verse"));
        assert_eq!(m[1].t, 20.0);
    }

    #[test]
    fn typed_times_edit_the_session_and_the_live_loop() {
        let mut v = view();
        let c = v.set_region(2.0, 6.0);
        v.note_sent(&c);
        v.save_loop_named("x");
        v.aux.dirty = false;
        let id = v.session.loops[0].id.clone();
        let cmds = v.set_loop_times(&id, 9.0, 3.0);
        assert_eq!((v.session.loops[0].a, v.session.loops[0].b), (3.0, 9.0));
        assert_eq!(ab(&v), (3.0, 9.0), "the active loop follows");
        assert!(v.aux.dirty && cmds.len() == 1);
        // Past the song end: clamped.
        v.set_loop_times(&id, 50.0, 90.0);
        assert_eq!(v.session.loops[0].b, 60.0);
        assert!(v.set_loop_times(&id, f64::NAN, 1.0).is_empty());
        v.set_loop_text(&id, "0:12", "0:15.5");
        assert_eq!((v.session.loops[0].a, v.session.loops[0].b), (12.0, 15.5));
        v.set_loop_text(&id, "10", "20");
        v.set_loop_text(&id, "oops", "30");
        assert_eq!((v.session.loops[0].a, v.session.loops[0].b), (10.0, 20.0));
    }

    #[test]
    fn loop_between_markers_either_order_and_to_the_next() {
        let mut v = view();
        let m1 = v.session.add_marker(4.0, 60.0, None);
        let m2 = v.session.add_marker(12.0, 60.0, None);
        let m3 = v.session.add_marker(30.0, 60.0, None);
        let c = v.loop_between_markers(&m2, &m1);
        assert_eq!(ab(&v), (4.0, 12.0));
        assert!(matches!(c[..], [_, Command::PlayFromA]));
        v.loop_from_marker(&m2);
        assert_eq!(ab(&v), (12.0, 30.0));
        assert!(v.loop_from_marker(&m3).is_empty(), "nothing after the last");
        assert!(v.loop_between_markers(&m1, &m1).is_empty());
    }

    #[test]
    fn loop_pack_round_trips_through_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("pack.json");
        let mut v = view();
        let c = v.set_region(2.0, 6.0);
        v.note_sent(&c);
        v.save_loop_named("Riff");
        v.session.add_marker(3.0, 60.0, Some("Hit"));
        v.export_loops_file(&file).unwrap();
        let mut w = view();
        assert_eq!(w.import_loops_file(&file).unwrap(), (1, 1));
        assert!(w.aux.dirty);
        assert_eq!(w.session.loops[0].name, "Riff");
        std::fs::write(&file, "{\"format\":\"nope\"}").unwrap();
        assert!(w.import_loops_file(&file).is_err());
        assert!(w.import_loops_file(&dir.path().join("none")).is_err());
    }
}
