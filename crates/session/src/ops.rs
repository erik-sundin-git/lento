// SPDX-License-Identifier: GPL-3.0-or-later
//! Pure operations on the session model (SPEC-LOOP-020, SPEC-MARK-001/002, SPEC-SESS-010 tempo grid).
//! No I/O. Conversions to and from `lento-types` live here; `extra` fields are never dropped.

use crate::model::{Eq, Loop, Marker, Session, TempoGrid};
use lento_types::{Clamped, LoopRegion, ParseError, Time, validate_name};

/// `TempoGrid::source` value for a grid from the song analysis; a user grid has no source.
const GRID_AUTO: &str = "auto";

/// Seconds after a marker within which "previous" goes to the marker before it (SPEC-MARK-002 AC1).
const PREV_WINDOW_S: f64 = 0.5;

/// A recalled named loop: the validated region plus what the caller must restore.
#[derive(Debug, Clone, PartialEq)]
pub struct Recalled {
    /// A/B repaired through `LoopRegion::new` (check `warning`).
    pub region: Clamped<LoopRegion>,
    /// Stored speed ratio in effect when saved, if any.
    pub speed: Option<f64>,
    pub beat_timed: bool,
    pub pre_roll_s: f64,
    /// Pitch, cents and EQ to restore: `Some` only with "loop owns settings" on and the loop
    /// saved with them (SPEC-LOOP-020 AC4).
    pub pitch_semitones: Option<i32>,
    pub cents: Option<i32>,
    pub eq: Option<Eq>,
}

/// Parse `#rrggbb` (case-insensitive) into 0xRRGGBB.
pub fn parse_color(s: &str) -> Option<u32> {
    let h = s.strip_prefix('#')?;
    if h.len() != 6 || !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(h, 16).ok()
}

/// Format as `#rrggbb`; the top byte is masked off.
pub fn format_color(c: u32) -> String {
    format!("#{:06x}", c & 0x00ff_ffff)
}

fn clamp_t(t: f64, duration: f64) -> f64 {
    if t.is_nan() {
        0.0
    } else {
        t.clamp(0.0, duration.max(0.0))
    }
}

/// Max numeric suffix of `prefix<n>` over `items`, plus one (never reuses a deleted id/number).
fn next_n<'a>(prefix: &str, items: impl Iterator<Item = &'a str>) -> usize {
    items
        .filter_map(|x| x.strip_prefix(prefix)?.parse::<usize>().ok())
        .max()
        .unwrap_or(0)
        + 1
}

fn region_of(a: f64, b: f64, duration: f64) -> Clamped<LoopRegion> {
    LoopRegion::new(
        Time::from_secs(a),
        Time::from_secs(b),
        Time::from_secs(duration),
    )
}

impl Session {
    // ---- named loops ----

    /// Save a named loop (SPEC-LOOP-020 AC1/2/4). A and B are validated through `LoopRegion::new`.
    /// Default name: label of the nearest marker at or before A, else "Loop N". The slot is the
    /// lowest free one in 1..=9, or `None` when all are taken (re-assign with `assign_slot`).
    /// Returns the new loop's id.
    pub fn save_loop(
        &mut self,
        a: f64,
        b: f64,
        duration: f64,
        name: Option<&str>,
        speed: Option<f64>,
        beat_timed: bool,
    ) -> String {
        let r = region_of(a, b, duration).value;
        let (a, b) = (r.a().secs(), r.b().secs());
        let name = name.map(str::to_owned).unwrap_or_else(|| {
            self.markers
                .iter()
                .filter(|m| m.t <= a)
                .max_by(|x, y| x.t.total_cmp(&y.t))
                .map(|m| m.label.clone())
                .unwrap_or_else(|| {
                    format!(
                        "Loop {}",
                        next_n("Loop ", self.loops.iter().map(|l| l.name.as_str()))
                    )
                })
        });
        let slot = (1..=9u8).find(|s| !self.loops.iter().any(|l| l.slot == Some(*s)));
        let id = format!(
            "loop{}",
            next_n("loop", self.loops.iter().map(|l| l.id.as_str()))
        );
        self.loops.push(Loop {
            id: id.clone(),
            name,
            slot,
            a,
            b,
            speed_override: speed,
            enabled: true,
            beat_timed,
            ..Loop::default()
        });
        if self.loop_owns_settings {
            self.capture_loop_settings(&id);
        }
        id
    }

    /// Give `id` slot 1..=9 (or `None`); any other loop holding that slot loses it. False if unknown.
    pub fn assign_slot(&mut self, id: &str, slot: Option<u8>) -> bool {
        if slot.is_some_and(|s| !(1..=9).contains(&s)) || !self.loops.iter().any(|l| l.id == id) {
            return false;
        }
        for l in &mut self.loops {
            if slot.is_some() && l.slot == slot {
                l.slot = None;
            }
            if l.id == id {
                l.slot = slot;
            }
        }
        true
    }

    /// Stores the current pitch, cents and EQ in loop `id` (SPEC-LOOP-020 AC4; `save_loop` does
    /// this when "loop owns settings" is on). False if unknown.
    pub fn capture_loop_settings(&mut self, id: &str) -> bool {
        let (p, c, eq) = (
            self.playback.pitch_semitones,
            self.playback.cents,
            self.eq.clone(),
        );
        let Some(l) = self.loops.iter_mut().find(|l| l.id == id) else {
            return false;
        };
        (l.pitch_semitones, l.cents, l.eq) = (Some(p), Some(c), Some(eq));
        true
    }

    /// Recall by id: makes it active (SPEC-LOOP-020 AC3). Looping on, moving the playhead to A and
    /// restoring speed are the caller's job. Stored A/B are repaired, not trusted.
    pub fn recall_loop(&mut self, id: &str, duration: f64) -> Option<Recalled> {
        let l = self.loops.iter().find(|l| l.id == id)?;
        let out = Recalled {
            region: region_of(l.a, l.b, duration),
            speed: l.speed_override,
            beat_timed: l.beat_timed,
            pre_roll_s: l.pre_roll_s,
            pitch_semitones: l.pitch_semitones.filter(|_| self.loop_owns_settings),
            cents: l.cents.filter(|_| self.loop_owns_settings),
            eq: l.eq.clone().filter(|_| self.loop_owns_settings),
        };
        self.active_loop = Some(id.to_owned());
        Some(out)
    }

    /// Recall by slot 1..=9.
    pub fn recall_slot(&mut self, slot: u8, duration: f64) -> Option<Recalled> {
        let id = self.loops.iter().find(|l| l.slot == Some(slot))?.id.clone();
        self.recall_loop(&id, duration)
    }

    /// Recalls the next (or previous) named loop in time order (A, then B), wrapping round
    /// (SPEC-LOOP-020 AC6). Relative to the active loop; with none active, to `from_a` (the
    /// playhead or the current A): the first loop starting after it, or the last starting before
    /// it. `None` when there are no loops. Returns the id with what to restore.
    pub fn step_loop(
        &mut self,
        forward: bool,
        from_a: f64,
        duration: f64,
    ) -> Option<(String, Recalled)> {
        let mut order: Vec<usize> = (0..self.loops.len()).collect();
        order.sort_by(|&x, &y| {
            let (l, m) = (&self.loops[x], &self.loops[y]);
            l.a.total_cmp(&m.a).then(l.b.total_cmp(&m.b))
        });
        let n = order.len();
        let active = self
            .active_loop
            .as_ref()
            .and_then(|id| order.iter().position(|&i| &self.loops[i].id == id));
        let at = match (active, forward) {
            (Some(k), true) => (k + 1) % n,
            (Some(k), false) => (k + n - 1) % n,
            (None, true) => order
                .iter()
                .position(|&i| self.loops[i].a > from_a + 1e-6)
                .unwrap_or(0),
            (None, false) => order
                .iter()
                .rposition(|&i| self.loops[i].a < from_a - 1e-6)
                .unwrap_or(n.checked_sub(1)?),
        };
        let id = self.loops.get(*order.get(at)?)?.id.clone();
        let r = self.recall_loop(&id, duration)?;
        Some((id, r))
    }

    /// "0" clears the active loop (SPEC-LOOP-020 AC2).
    pub fn clear_active_loop(&mut self) {
        self.active_loop = None;
    }

    /// Rename (SPEC-LOOP-020 AC5). `Ok(false)` if the id is unknown.
    pub fn rename_loop(&mut self, id: &str, name: &str) -> Result<bool, ParseError> {
        validate_name(name)?;
        Ok(self
            .loops
            .iter_mut()
            .find(|l| l.id == id)
            .map(|l| l.name = name.to_owned())
            .is_some())
    }

    /// Delete; clears `active_loop` if it was this one.
    pub fn delete_loop(&mut self, id: &str) -> bool {
        let n = self.loops.len();
        self.loops.retain(|l| l.id != id);
        if self.active_loop.as_deref() == Some(id) {
            self.active_loop = None;
        }
        self.loops.len() != n
    }

    // ---- markers ----

    /// Add a marker at `t` (clamped to `[0, duration]`), default label "Marker N" (SPEC-MARK-001).
    /// Keeps markers sorted (stable: equal times keep insertion order). Returns its id.
    pub fn add_marker(&mut self, t: f64, duration: f64, label: Option<&str>) -> String {
        let t = clamp_t(t, duration);
        let label = label.map(str::to_owned).unwrap_or_else(|| {
            let n = next_n("Marker ", self.markers.iter().map(|m| m.label.as_str()));
            lento_types::Marker::new(Time::from_secs(t), n).label
        });
        let id = format!(
            "m{}",
            next_n("m", self.markers.iter().map(|m| m.id.as_str()))
        );
        self.markers.push(Marker {
            id: id.clone(),
            t,
            label,
            ..Marker::default()
        });
        self.sort_markers();
        id
    }

    fn sort_markers(&mut self) {
        self.markers.sort_by(|x, y| x.t.total_cmp(&y.t));
    }

    pub fn rename_marker(&mut self, id: &str, label: &str) -> bool {
        self.markers
            .iter_mut()
            .find(|m| m.id == id)
            .map(|m| m.label = label.to_owned())
            .is_some()
    }

    /// Move a marker (clamped, re-sorted).
    pub fn move_marker(&mut self, id: &str, t: f64, duration: f64) -> bool {
        let Some(m) = self.markers.iter_mut().find(|m| m.id == id) else {
            return false;
        };
        m.t = clamp_t(t, duration);
        self.sort_markers();
        true
    }

    /// Set or clear a colour from `#rrggbb`. `#RGB` is rejected on purpose. Bad string: marker unchanged.
    pub fn set_marker_color(&mut self, id: &str, color: Option<&str>) -> Result<bool, ParseError> {
        let c = match color {
            Some(s) => Some(format_color(parse_color(s).ok_or_else(|| ParseError {
                what: "colour",
                input: s.to_owned(),
                reason: "expected #rrggbb",
            })?)),
            None => None,
        };
        Ok(self
            .markers
            .iter_mut()
            .find(|m| m.id == id)
            .map(|m| m.color = c)
            .is_some())
    }

    pub fn delete_marker(&mut self, id: &str) -> bool {
        let n = self.markers.len();
        self.markers.retain(|m| m.id != id);
        self.markers.len() != n
    }

    /// Sort markers by time. Call after `Store::open`; navigation does not depend on it.
    pub fn normalize(&mut self) {
        self.sort_markers();
    }

    /// Next marker strictly after `pos` (SPEC-MARK-002 AC1). Order-independent.
    pub fn next_marker(&self, pos: f64) -> Option<f64> {
        self.markers
            .iter()
            .map(|m| m.t)
            .filter(|&t| t > pos)
            .min_by(f64::total_cmp)
    }

    /// Previous marker; within 0.5 s after a marker it skips to the one before it.
    pub fn prev_marker(&self, pos: f64) -> Option<f64> {
        self.markers
            .iter()
            .map(|m| m.t)
            .filter(|&t| t < pos - PREV_WINDOW_S)
            .max_by(f64::total_cmp)
    }

    /// Marker `n` (1..=9, time order, order-independent) (SPEC-MARK-002 AC2).
    pub fn marker_number(&self, n: usize) -> Option<f64> {
        if !(1..=9).contains(&n) {
            return None;
        }
        let mut ts: Vec<f64> = self.markers.iter().map(|m| m.t).collect();
        ts.sort_by(f64::total_cmp);
        ts.get(n - 1).copied()
    }

    /// Marker as a `types::Marker`. A bad stored colour silently becomes `None`.
    pub fn marker_to_types(m: &Marker) -> lento_types::Marker {
        lento_types::Marker {
            time: Time::from_secs(m.t),
            label: m.label.clone(),
            color: m.color.as_deref().and_then(parse_color),
        }
    }

    // ---- tempo grid ----

    /// The stored grid as `types::TempoGrid`, plus the snap setting (SPEC-SESS-010). Bad stored
    /// values are clamped by `TempoGrid::new`.
    pub fn tempo_grid(&self) -> Option<(Clamped<lento_types::TempoGrid>, bool)> {
        let t = self.tempo.as_ref()?;
        let bars = t.beats_per_bar.min(255) as u8;
        Some((
            lento_types::TempoGrid::new(t.bpm, Time::from_secs(t.downbeat_s), bars),
            t.snap,
        ))
    }

    /// Store a grid; unknown fields of an existing grid are kept.
    pub fn set_tempo_grid(&mut self, g: &lento_types::TempoGrid, snap: bool) {
        let old = self.tempo.take();
        let snap_unit = old.as_ref().and_then(|t| t.snap_unit.clone());
        let extra = old.map(|t| t.extra).unwrap_or_default();
        self.tempo = Some(TempoGrid {
            bpm: g.bpm(),
            downbeat_s: g.downbeat.secs(),
            beats_per_bar: g.beats_per_bar().into(),
            snap,
            snap_unit,
            // Manual is the absent value, so a v1 session file saves unchanged (frozen format).
            source: None,
            extra,
        });
    }

    /// True when the stored grid came from the song analysis (M7-07); a grid without a source
    /// (old files) is manual.
    pub fn tempo_is_auto(&self) -> bool {
        self.tempo
            .as_ref()
            .is_some_and(|t| t.source.as_deref() == Some(GRID_AUTO))
    }

    /// Stores an analysed grid (source "auto") unless the user set one: no grid yet, or an
    /// earlier auto grid, which is replaced. Returns whether it was stored.
    pub fn set_auto_tempo_grid(&mut self, g: &lento_types::TempoGrid) -> bool {
        if self.tempo.is_some() && !self.tempo_is_auto() {
            return false;
        }
        let snap = self.tempo.as_ref().is_some_and(|t| t.snap);
        self.set_tempo_grid(g, snap);
        if let Some(t) = self.tempo.as_mut() {
            t.source = Some(GRID_AUTO.into());
        }
        true
    }

    pub fn clear_tempo_grid(&mut self) {
        self.tempo = None;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const D: f64 = 100.0;

    #[test]
    fn save_default_name_slots_and_flags() {
        let mut s = Session::default();
        let i1 = s.save_loop(10.0, 20.0, D, None, Some(0.7), true);
        assert_eq!(s.loops[0].name, "Loop 1");
        s.add_marker(8.0, D, Some("Verse"));
        let i2 = s.save_loop(10.0, 20.0, D, None, None, false);
        assert_eq!(s.loops[1].name, "Verse");
        assert_eq!((s.loops[0].slot, s.loops[1].slot), (Some(1), Some(2)));
        let r = s.recall_slot(1, D).unwrap();
        assert_eq!((r.speed, r.beat_timed), (Some(0.7), true));
        assert_eq!(s.active_loop.as_deref(), Some(i1.as_str()));
        assert!(s.recall_slot(9, D).is_none());
        assert_ne!(i1, i2);
    }

    #[test]
    fn next_and_previous_loop_follow_time_order_and_wrap() {
        let mut s = Session::default();
        assert!(s.step_loop(true, 0.0, D).is_none());
        // Saved out of time order: ids loop1 (30), loop2 (10), loop3 (20).
        for a in [30.0, 10.0, 20.0] {
            s.save_loop(a, a + 5.0, D, None, None, false);
        }
        let id = |s: &mut Session, fwd, from| s.step_loop(fwd, from, D).unwrap().0;
        // None active: relative to the playhead.
        assert_eq!(id(&mut s, true, 12.0), "loop3");
        assert_eq!(s.active_loop.as_deref(), Some("loop3"));
        // Active: the neighbour in time order, wrapping both ways.
        assert_eq!(id(&mut s, true, 0.0), "loop1");
        assert_eq!(id(&mut s, true, 0.0), "loop2");
        assert_eq!(id(&mut s, false, 0.0), "loop1");
        s.clear_active_loop();
        assert_eq!(id(&mut s, false, 12.0), "loop2");
        s.clear_active_loop();
        assert_eq!(
            id(&mut s, false, 5.0),
            "loop1",
            "before the first wraps to the last"
        );
        s.clear_active_loop();
        assert_eq!(
            id(&mut s, true, 90.0),
            "loop2",
            "after the last wraps to the first"
        );
        let r = s.step_loop(true, 0.0, D).unwrap().1;
        assert_eq!(r.region.value.a().secs(), 20.0);
    }

    #[test]
    fn slot_collision_and_overflow() {
        let mut s = Session::default();
        for i in 0..10 {
            s.save_loop(i as f64, i as f64 + 1.0, D, None, None, false);
        }
        assert_eq!(s.loops[9].slot, None, "tenth loop has no slot");
        assert!(s.assign_slot("loop10", Some(3)));
        assert_eq!(s.loops[2].slot, None);
        assert_eq!(s.loops[9].slot, Some(3));
        assert!(!s.assign_slot("loop1", Some(0)) && !s.assign_slot("nope", Some(1)));
        s.delete_loop("loop5");
        assert_eq!(
            s.save_loop(1.0, 2.0, D, None, None, false),
            "loop11",
            "ids are not reused"
        );
        assert_eq!(s.loops[9].slot, Some(5), "freed slot is reused");
        assert_eq!(s.loops[9].name, "Loop 11", "default name uses max+1");
    }

    #[test]
    fn rename_delete_clear() {
        let mut s = Session::default();
        let id = s.save_loop(1.0, 2.0, D, Some("x"), None, false);
        assert!(s.rename_loop(&id, "Solo").unwrap());
        assert!(s.rename_loop(&id, "3").is_err());
        assert_eq!(s.loops[0].name, "Solo");
        s.recall_loop(&id, D);
        s.clear_active_loop();
        assert_eq!(s.active_loop, None);
        s.recall_loop(&id, D);
        assert!(s.delete_loop(&id) && s.loops.is_empty() && s.active_loop.is_none());
    }

    #[test]
    fn invalid_stored_loops_are_repaired() {
        let mut s = Session::default();
        s.loops.push(Loop {
            id: "a".into(),
            a: 30.0,
            b: 10.0,
            ..Loop::default()
        });
        s.loops.push(Loop {
            id: "b".into(),
            a: 5.0,
            b: 5.001,
            ..Loop::default()
        });
        s.loops.push(Loop {
            id: "c".into(),
            a: 90.0,
            b: 500.0,
            ..Loop::default()
        });
        for id in ["a", "b", "c"] {
            let r = s.recall_loop(id, D).unwrap().region.value;
            assert!(
                r.a().secs() < r.b().secs() && r.b().secs() <= D && r.len_secs() >= 0.05 - 1e-9
            );
        }
        let r = s.recall_loop("a", D).unwrap().region.value;
        assert_eq!((r.a().secs(), r.b().secs()), (10.0, 30.0));
    }

    #[test]
    fn beat_timed_loop_keeps_exact_ab_when_grid_changes() {
        let mut s = Session::default();
        let g = lento_types::TempoGrid::new(120.0, Time::ZERO, 4).value;
        s.set_tempo_grid(&g, true);
        let id = s.save_loop(2.0, 6.0, D, None, None, true);
        s.set_tempo_grid(&g.doubled().value, true);
        let r = s.recall_loop(&id, D).unwrap();
        assert!(r.beat_timed);
        assert_eq!(
            (r.region.value.a().secs(), r.region.value.b().secs()),
            (2.0, 6.0)
        );
    }

    #[test]
    fn markers_sorted_clamped_labelled() {
        let mut s = Session::default();
        s.add_marker(50.0, D, None);
        let late = s.add_marker(500.0, D, None);
        let early = s.add_marker(-3.0, D, None);
        let ts: Vec<f64> = s.markers.iter().map(|m| m.t).collect();
        assert_eq!(ts, [0.0, 50.0, 100.0]);
        assert_eq!(s.markers[1].label, "Marker 1");
        s.add_marker(50.0005, D, Some("close"));
        assert_eq!(s.markers.len(), 4, "markers within 1 ms allowed");
        assert!(s.rename_marker(&late, "End"));
        assert!(s.move_marker(&early, 75.0, D));
        assert!(s.markers.iter().position(|m| m.id == early).unwrap() == 3 - 1);
        assert!(s.delete_marker(&early) && !s.delete_marker(&early));
    }

    #[test]
    fn navigation() {
        let mut s = Session::default();
        for t in [10.0, 20.0, 30.0] {
            s.add_marker(t, D, None);
        }
        assert_eq!(s.next_marker(20.0), Some(30.0));
        assert_eq!(s.next_marker(30.0), None);
        assert_eq!(s.prev_marker(20.0), Some(10.0), "at a marker");
        assert_eq!(s.prev_marker(20.3), Some(10.0), "just after");
        assert_eq!(s.prev_marker(20.5), Some(10.0), "exactly 0.5 s after");
        assert_eq!(s.prev_marker(20.4999), Some(10.0));
        s.markers.reverse();
        assert_eq!(
            (s.next_marker(15.0), s.prev_marker(25.0), s.marker_number(1)),
            (Some(20.0), Some(20.0), Some(10.0))
        );
        s.normalize();
        assert_eq!(s.markers[0].t, 10.0);
        assert_eq!(s.prev_marker(25.0), Some(20.0), "well after");
        assert_eq!(s.prev_marker(10.2), None);
        assert_eq!(s.marker_number(2), Some(20.0));
        assert_eq!(
            (s.marker_number(0), s.marker_number(4), s.marker_number(10)),
            (None, None, None)
        );
    }

    #[test]
    fn colours() {
        assert_eq!(parse_color("#FF8000"), Some(0xff8000));
        for bad in ["ff8000", "#fff", "#gg0000", "#ff80001", ""] {
            assert_eq!(parse_color(bad), None);
        }
        assert_eq!(format_color(0xff12_3456), "#123456");
        let mut s = Session::default();
        let id = s.add_marker(1.0, D, None);
        assert_eq!(s.set_marker_color(&id, Some("#00FF7f")), Ok(true));
        assert_eq!(s.markers[0].color.as_deref(), Some("#00ff7f"));
        assert_eq!(
            Session::marker_to_types(&s.markers[0]).color,
            Some(0x00ff7f)
        );
        assert!(s.set_marker_color(&id, Some("red")).is_err());
        assert_eq!(s.set_marker_color(&id, None), Ok(true));
        assert_eq!(s.markers[0].color, None);
    }

    #[test]
    fn tempo_grid_round_trip_keeps_extra() {
        let mut s: Session = serde_json::from_str(
            r#"{"tempo":{"bpm":90.0,"downbeat_s":0.5,"beats_per_bar":3,"snap":true,"future":7},"x":1}"#,
        )
        .unwrap();
        let (g, snap) = s.tempo_grid().unwrap();
        assert!(snap && g.warning.is_none());
        assert_eq!(
            (
                g.value.bpm(),
                g.value.beats_per_bar(),
                g.value.downbeat.secs()
            ),
            (90.0, 3, 0.5)
        );
        s.set_tempo_grid(&g.value.doubled().value, false);
        let t = s.tempo.as_ref().unwrap();
        assert_eq!((t.bpm, t.snap), (180.0, false));
        assert_eq!(t.extra["future"], 7);
        s.clear_tempo_grid();
        assert!(s.tempo_grid().is_none());
    }

    #[test]
    fn auto_grid_fills_only_when_no_manual_grid_and_user_edits_make_it_manual() {
        let g = lento_types::TempoGrid::new(100.0, Time::ZERO, 4).value;
        let h = lento_types::TempoGrid::new(140.0, Time::from_secs(1.0), 3).value;
        let mut s = Session::default();
        assert!(s.set_auto_tempo_grid(&g) && s.tempo_is_auto());
        assert!(s.set_auto_tempo_grid(&h), "an auto grid is replaced");
        assert_eq!(s.tempo.as_ref().unwrap().bpm, 140.0);
        s.set_tempo_grid(&g, true); // a user edit
        assert!(!s.tempo_is_auto());
        assert!(
            !s.set_auto_tempo_grid(&h),
            "a manual grid is never replaced"
        );
        assert_eq!(s.tempo.as_ref().unwrap().bpm, 100.0);
    }

    #[test]
    fn old_grid_without_source_is_manual_and_round_trips() {
        let mut s: Session = serde_json::from_str(
            r#"{"tempo":{"bpm":90.0,"downbeat_s":0.5,"beats_per_bar":4,"snap":true}}"#,
        )
        .unwrap();
        assert!(!s.tempo_is_auto());
        assert!(!s.set_auto_tempo_grid(&lento_types::TempoGrid::new(70.0, Time::ZERO, 4).value));
        let back: Session = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        s.clear_tempo_grid();
        assert!(s.set_auto_tempo_grid(&lento_types::TempoGrid::new(70.0, Time::ZERO, 4).value));
    }

    #[test]
    fn json_round_trip_after_ops_keeps_unknown_fields() {
        let mut s: Session = serde_json::from_str(
            r#"{"top":"keep","loops":[{"id":"loop1","name":"a","a":1.0,"b":2.0,"lx":1}],"markers":[{"id":"m1","t":1.0,"mx":2}]}"#,
        )
        .unwrap();
        s.save_loop(3.0, 4.0, D, None, None, false);
        s.rename_loop("loop1", "b").unwrap();
        s.rename_marker("m1", "z");
        s.add_marker(0.5, D, None);
        s.set_marker_color("m1", Some("#010203")).unwrap();
        let back: Session = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        assert_eq!(back.extra["top"], "keep");
        assert_eq!(back.loops[0].extra["lx"], 1);
        assert_eq!(back.markers[1].extra["mx"], 2);
    }
}
