// SPDX-License-Identifier: GPL-3.0-or-later
//! Loop, tempo-grid and marker editing keys of `play`: save, recall, rename and delete named loops, next and
//! previous loop, nudge, halve and double, loop N beats, grid edits, marker edits
//! (SPEC-LOOP-003/020/030/031, SPEC-MARK-001). Pure methods on `View`, like `train.rs`.

use lento_engine::Command;
use lento_session::Recalled;
use lento_types::{SnapUnit, Speed, Time};

use crate::actions::View;

/// What the arrow keys move once Tab has selected something (SPEC-LOOP-003).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sel {
    #[default]
    None,
    A,
    B,
    Whole,
    Downbeat,
}

impl Sel {
    pub fn name(self) -> String {
        match self {
            Sel::None => tr!("sel-none"),
            Sel::A => "A".into(),
            Sel::B => "B".into(),
            Sel::Whole => tr!("sel-whole"),
            Sel::Downbeat => tr!("sel-downbeat"),
        }
    }
}

impl View {
    pub(super) fn dur(&self) -> Time {
        Time::from_secs(if self.duration > 0.0 {
            self.duration
        } else {
            f64::MAX
        })
    }

    /// Tab: A, B, whole loop, downbeat (with a grid), none.
    pub fn cycle_sel(&mut self) {
        self.aux.sel = match self.aux.sel {
            Sel::None if self.region.is_some() => Sel::A,
            Sel::None | Sel::Whole if self.aux.grid.is_some() => Sel::Downbeat,
            Sel::None | Sel::Whole | Sel::Downbeat => Sel::None,
            Sel::A => Sel::B,
            Sel::B => Sel::Whole,
        };
        self.msg = tr!("msg-selected", "sel" => self.aux.sel.name());
    }

    /// Moves the selection by `delta` seconds (a snap unit per press with snapping on, for
    /// A, B and the whole loop: SPEC-LOOP-031 AC3). `sign` is the direction.
    pub fn nudge(&mut self, sign: f64, delta: f64) -> Vec<Command> {
        let d = sign * delta;
        if self.aux.sel == Sel::Downbeat {
            let Some(mut g) = self.aux.grid else {
                self.aux.sel = Sel::None;
                return vec![];
            };
            g.downbeat = Time::from_secs((g.downbeat.secs() + d).max(0.0));
            self.msg = tr!("msg-downbeat-secs", "s" => format!("{:.3}", g.downbeat.secs()));
            return vec![self.set_grid(g)];
        }
        let Some(r) = self.region else {
            self.msg = tr!("msg-no-loop-to-nudge");
            return vec![];
        };
        let dur = self.dur();
        let n = if sign < 0.0 { -1 } else { 1 };
        let moved = match (self.snap_grid(), self.aux.sel) {
            (Some((g, u)), Sel::A) => g.nudge_a_units(r, n, u),
            (Some((g, u)), Sel::B) => g.nudge_b_units(r, n, u, dur),
            (Some((g, u)), Sel::Whole) => g.nudge_loop_units(r, n, u, dur),
            (None, Sel::A) => r.nudge_a(d),
            (None, Sel::B) => r.nudge_b(d, dur),
            _ => r.nudge_whole(d, dur),
        };
        vec![self.edit_region(moved.a().secs(), moved.b().secs())]
    }

    /// Halves (`factor` 0.5) or doubles (2.0) the loop: B moves, A stays (SPEC-LOOP-031's
    /// neighbour in SPEC-LOOP-003: doubling stops at the song end).
    pub fn scale_loop(&mut self, factor: f64) -> Vec<Command> {
        let Some(r) = self.region else {
            self.msg = tr!("msg-no-loop");
            return vec![];
        };
        let (a, len) = (r.a().secs(), r.len_secs());
        vec![self.edit_region(a, a + len * factor)]
    }

    /// Moves the whole loop by `N` beats (default), `Nbar` bars or `Ns` seconds; negative is
    /// earlier. The length stays; the song's ends stop it. Beats and bars need a tempo.
    pub fn move_loop(&mut self, text: &str) -> Vec<Command> {
        let Some(r) = self.region else {
            self.msg = tr!("msg-no-loop-to-move");
            return vec![];
        };
        let t = text.trim().to_ascii_lowercase();
        let split = t
            .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+')))
            .unwrap_or(t.len());
        let (num, unit) = (t[..split].parse::<f64>(), t[split..].trim());
        let Ok(n) = num
            .map_err(|_| ())
            .and_then(|n| if n.is_finite() { Ok(n) } else { Err(()) })
        else {
            self.msg = tr!("msg-type-8-2-1bar-or-1");
            return vec![];
        };
        let grid = self.engine_grid();
        let (d, what) = match (unit, grid) {
            ("s" | "sec", _) => (n, "s"),
            ("" | "b" | "beat" | "beats", Some(g)) => (n * g.beat_len(), "beats"),
            ("bar" | "bars", Some(g)) => (n * g.beat_len() * f64::from(g.beats_per_bar()), "bars"),
            ("" | "b" | "beat" | "beats" | "bar" | "bars", None) => {
                self.msg = tr!("msg-no-tempo-p-types-a-bpm");
                return vec![];
            }
            _ => {
                self.msg = tr!("msg-unknown-unit", "unit" => format!("{unit:?}"));
                return vec![];
            }
        };
        let m = r.nudge_whole(d, self.dur());
        self.msg = tr!("msg-loop-moved", "n" => format!("{n:+}"), "what" => what);
        let mut cmds = vec![self.edit_region(m.a().secs(), m.b().secs())];
        // A loop that is off does not move the playhead.
        if self.looping && (self.pos < m.a().secs() || self.pos >= m.b().secs()) {
            cmds.push(if self.state == lento_engine::PlayState::Playing {
                Command::PlayFromA
            } else {
                Command::Seek { pos: m.a() }
            });
        }
        cmds
    }

    /// "Loop N beats from A" (A = the loop's start, else the A being set, else the playhead).
    pub fn loop_beats(&mut self, text: &str) -> Vec<Command> {
        let (Some((g, _)), Ok(n)) = (self.aux.grid.map(|g| (g, ())), text.trim().parse::<u32>())
        else {
            self.msg = if self.aux.grid.is_none() {
                tr!("msg-no-tempo-grid-p")
            } else {
                tr!("msg-bad-beats")
            };
            return vec![];
        };
        let a = self
            .region
            .map(|r| r.a().secs())
            .or(self.a)
            .unwrap_or(self.pos);
        let c = g.loop_from(Time::from_secs(a), n, SnapUnit::Beat, self.dur());
        self.msg = c
            .warning
            .map_or_else(|| tr!("msg-loop-beats", "n" => n), |w| w.to_string());
        vec![self.edit_region(c.value.a().secs(), c.value.b().secs())]
    }

    /// Halves or doubles the BPM (SPEC-LOOP-030 AC3).
    pub fn scale_bpm(&mut self, double: bool) -> Vec<Command> {
        let Some(g) = self.aux.grid else {
            self.msg = tr!("msg-no-tempo-tap-p-or-type");
            return vec![];
        };
        let c = if double { g.doubled() } else { g.halved() };
        self.msg = tr!("msg-tempo", "bpm" => format!("{:.2}", c.value.bpm()));
        vec![self.set_grid(c.value)]
    }

    /// Clears the grid (SPEC-LOOP-030 AC4); `sync_grid` tells the engine.
    pub fn clear_grid(&mut self) {
        self.aux.grid = None;
        self.aux.sel = if self.aux.sel == Sel::Downbeat {
            Sel::None
        } else {
            self.aux.sel
        };
        self.session.clear_tempo_grid();
        self.msg = tr!("msg-tempo-cleared");
    }

    /// Saves the loop with the speed in effect (SPEC-LOOP-020 AC1, AC4).
    pub fn save_loop_key(&mut self) {
        let Some(r) = self.region else {
            self.msg = tr!("msg-no-loop-to-save-set-a");
            return;
        };
        let beat_timed = self.snap_grid().is_some();
        let (a, b) = (r.a().secs(), r.b().secs());
        let id = self.session.save_loop(
            a,
            b,
            self.duration,
            None,
            Some(self.speed.ratio()),
            beat_timed,
        );
        self.session.active_loop = Some(id.clone());
        if let Some(l) = self.session.loops.iter().find(|l| l.id == id) {
            self.msg = match l.slot {
                Some(s) => tr!("msg-saved-loop-slot", "name" => l.name, "slot" => s),
                None => tr!("msg-saved-loop", "name" => l.name),
            };
        }
    }

    /// What recalling a loop does (SPEC-LOOP-020 AC3): A and B set, looping on, the playhead at
    /// A (playing from A when playing, so pre-roll and count-in apply), the stored speed back.
    fn recalled(&mut self, r: Recalled, name: &str) -> Vec<Command> {
        let mut c = vec![self.set_region(r.region.value.a().secs(), r.region.value.b().secs())];
        if let Some(sp) = r.speed {
            self.speed = Speed::from_ratio(sp).value;
            self.aux.pending_params += 1;
            c.push(Command::SetSpeed(self.speed.ratio()));
        }
        c.push(if self.state == lento_engine::PlayState::Playing {
            Command::PlayFromA
        } else {
            Command::Seek {
                pos: r.region.value.a(),
            }
        });
        self.msg = tr!("msg-loop-named", "name" => name);
        c
    }

    fn active_loop(&self) -> Option<(String, String)> {
        let id = self.session.active_loop.as_deref()?;
        let l = self.session.loops.iter().find(|l| l.id == id)?;
        Some((l.id.clone(), l.name.clone()))
    }

    fn loop_name(&self) -> String {
        self.active_loop().map_or(String::new(), |(_, n)| n)
    }

    pub fn recall_slot_key(&mut self, slot: u8) -> Vec<Command> {
        match self.session.recall_slot(slot, self.duration) {
            Some(r) => {
                let name = self.loop_name();
                self.recalled(r, &name)
            }
            None => {
                self.msg = tr!("msg-no-loop-in-slot", "slot" => slot);
                vec![]
            }
        }
    }

    /// Next or previous named loop (SPEC-LOOP-020 AC6).
    pub fn step_loop_key(&mut self, forward: bool) -> Vec<Command> {
        let from = self.region.map_or(self.pos, |r| r.a().secs());
        match self.session.step_loop(forward, from, self.duration) {
            Some((_, r)) => {
                let name = self.loop_name();
                self.recalled(r, &name)
            }
            None => {
                self.msg = tr!("msg-no-saved-loops-ctrl-l-or");
                vec![]
            }
        }
    }

    /// `--loop @name` on open: recalls the saved loop with that name (SPEC-LOOP-020 AC3).
    pub fn recall_named(&mut self, name: &str) -> Vec<Command> {
        let Some(id) = self
            .session
            .loops
            .iter()
            .find(|l| l.name == name)
            .map(|l| l.id.clone())
        else {
            self.msg = tr!("msg-no-loop-named", "name" => name);
            return vec![];
        };
        self.recall_loop_by(&id, name)
    }

    /// Recalls the saved loop with this id (an overview click, SPEC-GUI-013 AC2).
    pub fn recall_loop_id(&mut self, id: &str) -> Vec<Command> {
        let name = self
            .session
            .loops
            .iter()
            .find(|l| l.id == id)
            .map(|l| l.name.clone())
            .unwrap_or_default();
        self.recall_loop_by(id, &name)
    }

    fn recall_loop_by(&mut self, id: &str, name: &str) -> Vec<Command> {
        match self.session.recall_loop(id, self.duration) {
            Some(r) => self.recalled(r, name),
            None => vec![],
        }
    }

    /// Opens the rename prompt for the active named loop (SPEC-LOOP-020 AC5).
    pub fn rename_loop_key(&mut self) {
        match self.active_loop() {
            Some((id, name)) => {
                self.aux.marker_target = Some(id);
                self.aux.prompt = Some(crate::actions::Prompt {
                    kind: crate::actions::PromptKind::LoopRename,
                    buf: name,
                });
            }
            None => self.msg = tr!("msg-no-saved-loop-is-active-1"),
        }
    }

    pub fn rename_loop_commit(&mut self, name: &str) {
        let (id, name) = (self.aux.marker_target.take(), name.trim());
        self.msg = match id.map(|id| self.session.rename_loop(&id, name)) {
            Some(Ok(true)) => tr!("msg-loop-renamed", "name" => name),
            Some(Err(e)) => tr!("msg-loop-not-renamed-why", "e" => e),
            _ => tr!("msg-loop-not-renamed"),
        };
    }

    /// Deletes the active named loop; the temporary A-B loop stays (SPEC-LOOP-020 AC5).
    pub fn delete_loop_key(&mut self) {
        self.msg = match self.active_loop() {
            Some((id, name)) => {
                self.session.delete_loop(&id);
                tr!("msg-deleted-loop", "name" => name)
            }
            None => "no saved loop is active (1-9 recalls one)".into(),
        };
    }

    /// The marker nearest the playhead: the one `x`, `w` and `v` act on.
    pub fn nearest_marker(&self) -> Option<(String, String)> {
        self.session
            .markers
            .iter()
            .min_by(|x, y| (x.t - self.pos).abs().total_cmp(&(y.t - self.pos).abs()))
            .map(|m| (m.id.clone(), m.label.clone()))
    }

    pub fn delete_marker_key(&mut self) {
        self.msg = match self.nearest_marker() {
            Some((id, label)) => {
                self.session.delete_marker(&id);
                self.aux.dirty = true;
                tr!("msg-deleted-marker", "label" => label)
            }
            None => "no marker".into(),
        };
    }

    /// Opens the rename or move prompt for the nearest marker.
    pub fn edit_marker_key(&mut self, kind: crate::actions::PromptKind) {
        match self.nearest_marker() {
            Some((id, label)) => {
                self.aux.marker_target = Some(id);
                self.aux.prompt = Some(crate::actions::Prompt {
                    kind,
                    buf: if kind == crate::actions::PromptKind::MarkerRename {
                        label
                    } else {
                        String::new()
                    },
                });
            }
            None => self.msg = tr!("msg-no-marker"),
        }
    }

    pub fn rename_marker_commit(&mut self, name: &str) {
        let (id, name) = (self.aux.marker_target.take(), name.trim());
        self.msg = match id {
            Some(id) if !name.is_empty() && self.session.rename_marker(&id, name) => {
                self.aux.dirty = true;
                tr!("msg-marker-renamed", "name" => name)
            }
            _ => tr!("msg-marker-not-renamed"),
        };
    }

    pub fn move_marker_commit(&mut self, t: f64) {
        self.msg = match self.aux.marker_target.take() {
            Some(id) if self.session.move_marker(&id, t, self.duration) => {
                self.aux.dirty = true;
                tr!("msg-marker-moved", "t" => crate::fmt_time(t))
            }
            _ => tr!("msg-marker-not-moved"),
        };
    }

    /// The label of marker `id`.
    pub fn marker_label(&self, id: &str) -> Option<String> {
        self.session
            .markers
            .iter()
            .find(|m| m.id == id)
            .map(|m| m.label.clone())
    }

    /// Renames marker `id` (the window's double-click); an empty name changes nothing.
    pub fn rename_marker_id(&mut self, id: &str, name: &str) {
        self.aux.marker_target = Some(id.to_owned());
        self.rename_marker_commit(name);
    }

    /// Moves marker `id` to `t` seconds (the window's drag).
    pub fn move_marker_id(&mut self, id: &str, t: f64) {
        self.aux.marker_target = Some(id.to_owned());
        self.move_marker_commit(t);
    }

    /// Deletes marker `id` (the window's context menu).
    pub fn delete_marker_id(&mut self, id: &str) {
        if let Some(label) = self.marker_label(id) {
            self.session.delete_marker(id);
            self.aux.dirty = true;
            self.msg = tr!("msg-deleted-marker", "label" => label);
        }
    }
}
