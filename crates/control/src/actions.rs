// SPDX-License-Identifier: GPL-3.0-or-later
//! The shared action set (SPEC-INPUT-001) as data: key -> `Action` -> engine commands.
//! `plan` is pure (no I/O), so every front end and test can reuse the names and the map.

use lento_engine::{Command, PlayState};
use lento_session::Session;
use lento_types::{LoopRegion, Pitch, SnapUnit, Speed, TempoGrid, Time, TimeRef, tap_tempo};

use crate::practice::Ctx;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    TogglePlay,
    PlayFromLastStart,
    PlayFromLoopStart,
    GoStart,
    GoEnd,
    /// Relative seek in seconds.
    Seek(f64),
    SetA,
    SetB,
    ToggleLoop,
    ClearLoop,
    AddMarker,
    PrevMarker,
    NextMarker,
    GotoMarker(u8),
    /// Percentage points.
    SpeedStep(f64),
    SpeedReset,
    /// Cents.
    PitchStep(i32),
    PitchReset,
    /// Open the one-line prompt for a marker name, a typed A or B, or a go-to time.
    Prompt(PromptKind),
    /// Tap tempo (SPEC-LOOP-030 AC2).
    Tap,
    SetDownbeat,
    /// Beat, bar, off.
    ToggleSnap,
    /// Trainer start / stop (SPEC-TRAIN-001).
    ToggleTrainer,
    /// Count-in and pre-roll off / back on.
    ToggleCount,
    /// Save the loop as a named loop (Ctrl+L, or `S`).
    SaveLoop,
    RecallSlot(u8),
    /// Next / previous named loop.
    StepLoop(bool),
    /// Rename / delete the active named loop (SPEC-LOOP-020 AC5).
    RenameLoop,
    DeleteLoop,
    /// Tab: select A, B, the whole loop or the downbeat.
    CycleSel,
    /// 1 ms nudge of the selection (Ctrl+Left/Right).
    NudgeFine(f64),
    HalveLoop,
    DoubleLoop,
    HalveBpm,
    DoubleBpm,
    ClearGrid,
    DeleteMarker,
    EditMarker(PromptKind),
    Help,
    SaveSession,
    Quit,
    /// EQ, mix, bypass and reset (`mix.rs`).
    Mix(crate::mix::MixAction),
    /// The stem mixer (`mixer.rs`).
    Stem(crate::mixer::StemAction),
    /// Next (`true`) / previous track of the playlist (M4-20).
    Track(bool),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PromptKind {
    Bpm,
    Marker,
    A,
    B,
    Goto,
    /// Trainer settings: `START TARGET STEP EVERY`.
    Trainer,
    /// Practice settings: `pre 2 gap 1b count 4 beats 8 every on`.
    Practice,
    /// Loop N beats from A.
    LoopBeats,
    /// Move the whole loop by N beats, bars or seconds.
    LoopMove,
    MarkerRename,
    MarkerMove,
    LoopRename,
}

/// The text being typed on the prompt line.
#[derive(Debug)]
pub struct Prompt {
    pub kind: PromptKind,
    pub buf: String,
}

impl PromptKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Bpm => "BPM",
            Self::Marker => "marker name",
            Self::A => "A at",
            Self::B => "B at",
            Self::Goto => "go to",
            Self::Trainer => "trainer start target step every",
            Self::Practice => "pre/gap/count/beats/every",
            Self::LoopBeats => "loop beats",
            Self::LoopMove => "move loop by (8, -2, 1bar, 1.5s)",
            Self::MarkerRename => "rename marker",
            Self::MarkerMove => "move marker to",
            Self::LoopRename => "rename loop",
        }
    }
}

/// What the player knows between ticks. Loop, speed and pitch are tracked here as they are
/// commanded, so planning never waits on the engine.
#[derive(Debug)]
pub struct View {
    pub state: PlayState,
    pub pos: f64,
    pub duration: f64,
    pub speed: Speed,
    pub pitch: Pitch,
    pub a: Option<f64>,
    pub b: Option<f64>,
    pub region: Option<LoopRegion>,
    pub looping: bool,
    pub session: Session,
    /// Short message for the status area (SPEC-INPUT-001 AC2).
    pub msg: String,
    pub aux: Aux,
}

/// Player state that is not the engine's: bookkeeping and the UI modes.
#[derive(Debug)]
pub struct Aux {
    /// Speed and pitch commands sent whose `ParamsChanged` echo has not been read yet. The
    /// optimistic `View::speed`/`pitch` stay authoritative until it is zero.
    pub pending_params: u32,
    pub prompt: Option<Prompt>,
    pub grid: Option<TempoGrid>,
    /// Snapping of A and B to the grid (on by default once a grid exists, SPEC-LOOP-031).
    pub snap_on: bool,
    pub unit: SnapUnit,
    /// Tap times in seconds (monotonic UI clock).
    pub taps: Vec<f64>,
    pub clock: f64,
    /// The key help overlay is open; Up/Down scroll it, any other key closes it.
    pub help: bool,
    /// First visible help line, and the largest useful one (set by the last draw).
    pub help_scroll: usize,
    pub help_max: std::cell::Cell<usize>,
    /// Something the session stores may have changed since the autosave last looked.
    pub dirty: bool,
    /// A key was pressed since the last `sync`: only then can the loop be the user's change.
    pub keyed: bool,
    /// The (region, looping) last written to, or restored from, the session.
    pub loop_base: Option<(Option<LoopRegion>, bool)>,
    /// Trainer, count-in, pre-roll and gap (`train.rs`).
    pub pr: crate::train::Pr,
    /// What the arrow keys nudge (Tab).
    pub sel: crate::loopkeys::Sel,
    /// The plain-arrow nudge step in seconds (settings, default 10 ms); Shift stays 100 ms.
    pub nudge_step: f64,
    /// The marker the open rename or move prompt is for.
    pub marker_target: Option<String>,
    /// After a seek: the expected playhead and the clock until which an engine position far
    /// from it is stale (sent before the seek was applied).
    pub hold_pos: Option<(f64, f64)>,
    /// After a loop command: the expected (region, looping) and the clock until which an
    /// engine loop echo that differs is stale (it answers an earlier command).
    pub hold_loop: Option<(Option<LoopRegion>, bool, f64)>,
    /// Opt-in key trace for bug reports (`LENTO_TRACE=<file>`), UI thread only.
    pub trace: Option<std::fs::File>,
    /// Limiter, mono processing and user EQ presets (`mix.rs`).
    pub mix: crate::mix::MixState,
    /// The playlist and the track that plays (`playlist.rs`).
    pub nav: crate::playlist::Nav,
    /// The loaded stems and the selection (`mixer.rs`); None without stems.
    pub stems: Option<crate::mixer::Mixer>,
    /// Cached stems found at open and the model they are from: `restore` loads them into
    /// the engine and starts the mixer.
    pub stems_offer: Option<(crate::stems::SongStems, String)>,
}

impl Aux {
    /// Opens the trace file named by `LENTO_TRACE` (appending); off when unset.
    pub fn open_trace() -> Option<std::fs::File> {
        let path = std::env::var_os("LENTO_TRACE")?;
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .ok()
    }
}

impl Default for Aux {
    fn default() -> Self {
        Self {
            pending_params: 0,
            prompt: None,
            grid: None,
            snap_on: true,
            unit: SnapUnit::Beat,
            taps: Vec::new(),
            clock: 0.0,
            help: false,
            help_scroll: 0,
            help_max: Default::default(),
            dirty: false,
            keyed: false,
            loop_base: None,
            pr: crate::train::Pr::default(),
            sel: crate::loopkeys::Sel::None,
            nudge_step: 0.01,
            marker_target: None,
            hold_pos: None,
            hold_loop: None,
            trace: None,
            mix: crate::mix::MixState::default(),
            nav: crate::playlist::Nav::default(),
            stems: None,
            stems_offer: None,
        }
    }
}

/// What `plan` asks the player to do besides sending commands.
#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    pub commands: Vec<Command>,
    pub save: bool,
    pub quit: bool,
}

/// How long a local seek or loop change wins over engine reports that disagree (seconds).
const HOLD_SECS: f64 = 0.5;

impl View {
    /// Notes a command sent to the engine, so stale reports cannot undo it (`hold_pos`,
    /// `hold_loop`).
    pub fn note_sent(&mut self, c: &Command) {
        let until = self.aux.clock + HOLD_SECS;
        match c {
            Command::Seek { pos } => self.aux.hold_pos = Some((pos.secs(), until)),
            Command::PlayFromA => {
                if let Some(r) = self.region {
                    let a = (r.a().secs() - self.aux.pr.pre_roll).max(0.0);
                    self.aux.hold_pos = Some((a, until));
                }
            }
            Command::SetLoop(r) => self.aux.hold_loop = Some((*r, r.is_some(), until)),
            Command::SetLoopRegion(r) => {
                self.aux.hold_loop = Some((Some(*r), self.looping, until));
            }
            Command::SetLooping(on) => self.aux.hold_loop = Some((self.region, *on, until)),
            _ => {}
        }
    }

    /// The playhead to show: the engine's, unless a seek just sent has not reached it yet.
    pub fn take_pos(&mut self, engine_pos: f64) {
        self.pos = match self.aux.hold_pos {
            Some((p, until)) if (engine_pos - p).abs() > 0.3 && self.aux.clock < until => p,
            _ => {
                self.aux.hold_pos = None;
                engine_pos
            }
        };
    }

    /// Whether a loop echo is current: it matches the last loop command, or that one is old.
    pub fn loop_echo_is_current(&mut self, region: Option<LoopRegion>, on: bool) -> bool {
        match self.aux.hold_loop {
            Some((r, o, until)) if (r, o) != (region, on) && self.aux.clock < until => false,
            _ => {
                self.aux.hold_loop = None;
                true
            }
        }
    }

    pub fn set_region(&mut self, p: f64, q: f64) -> Command {
        let (p, q, d) = (
            Time::from_secs(p),
            Time::from_secs(q),
            // Unknown while the song loads: clamp nothing here, the engine fits it.
            Time::from_secs(if self.duration > 0.0 {
                self.duration
            } else {
                f64::MAX
            }),
        );
        let r = LoopRegion::new(p, q, d).value;
        (self.a, self.b) = (Some(r.a().secs()), Some(r.b().secs()));
        (self.region, self.looping) = (Some(r), true);
        Command::SetLoop(Some(r))
    }

    /// Moves or resizes the existing loop to `p`..`q`, keeping looping on or off
    /// (SPEC-GUI-010 AC9). No loop yet: a new one, looping on (as `set_region`).
    pub fn edit_region(&mut self, p: f64, q: f64) -> Command {
        let keep = self.looping;
        if self.region.is_none() {
            return self.set_region(p, q);
        }
        match self.set_region(p, q) {
            Command::SetLoop(Some(r)) => {
                self.looping = keep;
                Command::SetLoopRegion(r)
            }
            c => c,
        }
    }

    /// `[` / `]`: sets the point at the playhead; when that makes a loop the playhead is
    /// outside of, go to A at once (typed times do not, SPEC-LOOP-001 AC5).
    fn point_at_playhead(&mut self, is_a: bool) -> Vec<Command> {
        // `[` after a loop starts a new one: the old loop goes, A waits for `]` (owner
        // decision 2026-11-14; SPEC-LOOP-001 AC2).
        if let Some(r) = self.region.filter(|_| is_a) {
            let t = self.snap_grid().map_or(self.pos, |(g, u)| {
                g.snap(Time::from_secs(self.pos), u).secs()
            });
            if t >= r.b().secs() {
                (self.a, self.b, self.region, self.looping) = (Some(t), None, None, false);
                self.msg = tr!("msg-new-loop-a-set-set-b");
                return vec![Command::SetLoop(None)];
            }
        }
        let mut cmds = self.point(is_a, self.pos, true);
        if let Some(r) = self.region.filter(|_| !cmds.is_empty()) {
            let (a, b) = (r.a().secs(), r.b().secs());
            // `]` sets B at the playhead, even when snapping put B a little past it.
            if !is_a || self.pos < a || self.pos >= b {
                cmds.push(if self.state == PlayState::Playing {
                    Command::PlayFromA
                } else {
                    Command::Seek { pos: r.a() }
                });
            }
        }
        cmds
    }

    /// Sets A or B (`snap` applies the tempo grid; typed times are not snapped).
    fn point(&mut self, is_a: bool, t: f64, snap: bool) -> Vec<Command> {
        let snapped = snap.then(|| self.snap_grid()).flatten();
        let t = snapped.map_or(t, |(g, u)| g.snap(Time::from_secs(t), u).secs());
        let (me, other) = if is_a {
            (&mut self.a, self.b)
        } else {
            (&mut self.b, self.a)
        };
        *me = Some(t);
        match other {
            Some(o) if snapped.is_some() => {
                let (p, q) = if is_a { (t, o) } else { (o, t) };
                vec![self.snapped_region(p, q)]
            }
            Some(o) if is_a => vec![self.edit_region(t, o)],
            Some(o) => vec![self.edit_region(o, t)],
            None => {
                self.msg = tr!(
                    "msg-point-set",
                    "set" => if is_a { "A" } else { "B" },
                    "other" => if is_a { "B" } else { "A" }
                );
                vec![]
            }
        }
    }

    pub(super) fn snap_grid(&self) -> Option<(TempoGrid, SnapUnit)> {
        self.aux
            .grid
            .filter(|_| self.aux.snap_on)
            .map(|g| (g, self.aux.unit))
    }

    /// A region of whole snap units, at least one (SPEC-LOOP-031 AC2).
    fn snapped_region(&mut self, p: f64, q: f64) -> Command {
        let Some((g, u)) = self.snap_grid() else {
            return self.edit_region(p, q);
        };
        // Unknown while the song loads: `dur()` keeps the loop at the points asked for.
        let r = g
            .snap_loop(Time::from_secs(p), Time::from_secs(q), u, self.dur())
            .value;
        self.edit_region(r.a().secs(), r.b().secs())
    }

    /// Adopts a tempo grid: kept in the session, sent to the engine.
    pub fn set_grid(&mut self, g: TempoGrid) -> Command {
        self.aux.grid = Some(g);
        self.aux.pr.sent_grid = Some(g);
        self.store_grid();
        Command::SetTempoGrid(Some(g))
    }

    fn store_grid(&mut self) {
        let Some(g) = self.aux.grid else { return };
        self.session.set_tempo_grid(&g, self.aux.snap_on);
        if let Some(t) = self.session.tempo.as_mut() {
            t.snap_unit = Some(
                if self.aux.unit == SnapUnit::Bar {
                    "bar"
                } else {
                    "beat"
                }
                .into(),
            );
        }
    }

    /// Reads the stored grid and snap setting (on open).
    pub fn load_grid(&mut self) -> Option<Command> {
        let (g, on) = self.session.tempo_grid()?;
        self.aux.snap_on = on;
        self.aux.unit = match self
            .session
            .tempo
            .as_ref()
            .and_then(|t| t.snap_unit.as_deref())
        {
            Some("bar") => SnapUnit::Bar,
            _ => SnapUnit::Beat,
        };
        self.aux.grid = Some(g.value);
        self.aux.pr.sent_grid = Some(g.value);
        Some(Command::SetTempoGrid(Some(g.value)))
    }

    fn grid_with_bpm(&self, bpm: f64) -> TempoGrid {
        let (d, bars) = self.aux.grid.map_or((Time::from_secs(0.0), 4), |g| {
            (g.downbeat, g.beats_per_bar())
        });
        TempoGrid::new(bpm, d, bars).value
    }

    fn pitch_cmd(&self) -> Command {
        Command::SetPitch {
            semitones: self.pitch.semitones(),
            cents: self.pitch.cents(),
        }
    }

    fn marker_seek(&mut self, t: Option<f64>) -> Vec<Command> {
        match t {
            Some(t) => vec![Command::Seek {
                pos: Time::from_secs(t),
            }],
            None => {
                self.msg = tr!("msg-no-such-marker");
                vec![]
            }
        }
    }
}

/// Turns an action into engine commands and updates the view. An action the state cannot
/// perform does nothing and sets a short message (SPEC-INPUT-001 AC2).
pub fn plan(v: &mut View, action: Action) -> Plan {
    let seek = |t: f64| {
        vec![Command::Seek {
            pos: Time::from_secs(t),
        }]
    };
    let commands = match action {
        Action::TogglePlay => vec![Command::TogglePlay],
        Action::PlayFromLastStart => vec![Command::PlayFromLastStart],
        Action::PlayFromLoopStart if v.region.is_some() => {
            v.looping = true; // PlayFromA turns looping on
            vec![Command::PlayFromA]
        }
        Action::PlayFromLoopStart | Action::GoStart => seek(0.0),
        Action::GoEnd => seek(v.duration),
        Action::Seek(d) if v.aux.sel != crate::loopkeys::Sel::None => {
            // Arrows move the selection: `nudge_step` (10 ms), Shift 100 ms (SPEC-GUI-020).
            v.nudge(
                d.signum(),
                if d.abs() > 5.0 { 0.1 } else { v.aux.nudge_step },
            )
        }
        Action::Seek(d) => seek(v.pos + d),
        Action::NudgeFine(s) if v.aux.sel != crate::loopkeys::Sel::None => v.nudge(s, 0.001),
        Action::NudgeFine(_) => {
            v.msg = tr!("msg-tab-selects-what-to-nudge");
            vec![]
        }
        Action::SaveLoop => {
            v.save_loop_key();
            vec![]
        }
        Action::RecallSlot(n) => v.recall_slot_key(n),
        Action::StepLoop(fwd) => v.step_loop_key(fwd),
        Action::RenameLoop => {
            v.rename_loop_key();
            vec![]
        }
        Action::DeleteLoop => {
            v.delete_loop_key();
            vec![]
        }
        Action::CycleSel => {
            v.cycle_sel();
            vec![]
        }
        Action::HalveLoop => v.scale_loop(0.5),
        Action::DoubleLoop => v.scale_loop(2.0),
        Action::HalveBpm => v.scale_bpm(false),
        Action::DoubleBpm => v.scale_bpm(true),
        Action::ClearGrid => {
            v.clear_grid();
            vec![]
        }
        Action::DeleteMarker => {
            v.delete_marker_key();
            vec![]
        }
        Action::EditMarker(kind) => {
            v.edit_marker_key(kind);
            vec![]
        }
        Action::SetA => v.point_at_playhead(true),
        Action::SetB => v.point_at_playhead(false),
        Action::ToggleLoop if v.region.is_some() => {
            v.looping = !v.looping;
            vec![Command::SetLooping(v.looping)]
        }
        Action::ToggleLoop => {
            v.msg = tr!("msg-no-loop-set-a-and-b");
            vec![]
        }
        Action::ClearLoop => {
            (v.a, v.b, v.region, v.looping) = (None, None, None, false);
            // SPEC-LOOP-020 AC2: no saved loop stays active, so W/X/;/' don't act on it.
            v.session.clear_active_loop();
            vec![Command::SetLoop(None)]
        }
        Action::AddMarker => {
            v.session.add_marker(v.pos, v.duration, None);
            v.aux.dirty = true;
            v.msg = tr!("msg-marker-added");
            vec![]
        }
        Action::PrevMarker => v.marker_seek(v.session.prev_marker(v.pos)),
        Action::NextMarker => v.marker_seek(v.session.next_marker(v.pos)),
        Action::GotoMarker(n) => v.marker_seek(v.session.marker_number(usize::from(n))),
        Action::SpeedStep(d) => {
            v.speed = Speed::from_percent(v.speed.percent() + d).value;
            v.aux.pending_params += 1;
            v.msg = tr!("msg-speed-step", "pct" => format!("{:.0}", v.speed.percent()), "d" => format!("{d:+}"));
            vec![Command::SetSpeed(v.speed.ratio())]
        }
        Action::SpeedReset => {
            v.speed = Speed::NORMAL;
            v.aux.pending_params += 1;
            vec![Command::SetSpeed(1.0)]
        }
        Action::PitchStep(c) => {
            v.pitch = Pitch::from_cents(v.pitch.total_cents() + c).value;
            v.aux.pending_params += 1;
            vec![v.pitch_cmd()]
        }
        Action::Mix(m) => v.mix_plan(m),
        Action::Stem(a) => v.stem_plan(a),
        Action::PitchReset => {
            v.remember_pitch();
            v.pitch = Pitch::ZERO;
            v.aux.pending_params += 1;
            vec![v.pitch_cmd()]
        }
        Action::Prompt(kind) => {
            let buf = if kind == PromptKind::Practice {
                v.practice_prompt_text()
            } else {
                String::new()
            };
            v.aux.prompt = Some(Prompt { kind, buf });
            vec![]
        }
        Action::ToggleTrainer if v.aux.pr.running() => vec![Command::StopTrainer],
        Action::ToggleTrainer if v.region.is_none() => {
            v.msg = tr!("msg-trainer-needs-a-loop-set-a-2");
            vec![]
        }
        Action::ToggleTrainer => {
            v.looping = true; // the trainer turns looping on and plays from A
            vec![Command::StartTrainer(v.aux.pr.trainer)]
        }
        Action::ToggleCount => v.toggle_count(),
        Action::Help => {
            v.aux.help = true;
            v.aux.help_scroll = 0;
            vec![]
        }
        Action::Tap if v.state != PlayState::Playing => {
            v.msg = tr!("msg-tap-tempo-while-playing");
            vec![]
        }
        Action::Tap => {
            let c = v.aux.clock;
            v.aux.taps.push(c);
            v.aux.taps.drain(..v.aux.taps.len().saturating_sub(32));
            match tap_tempo(&v.aux.taps, v.speed) {
                Some(bpm) => {
                    let g = v.grid_with_bpm(bpm);
                    v.msg = tr!("msg-tempo", "bpm" => format!("{:.2}", g.bpm()));
                    vec![v.set_grid(g)]
                }
                None => {
                    let t = &v.aux.taps;
                    let n = t
                        .windows(2)
                        .rev()
                        .take_while(|w| w[1] - w[0] <= 2.0)
                        .count()
                        + 1;
                    v.msg = tr!("msg-tap", "n" => n);
                    vec![]
                }
            }
        }
        Action::SetDownbeat => match v.aux.grid {
            Some(mut g) => {
                g.downbeat = Time::from_secs(v.pos);
                v.msg = tr!("msg-downbeat-at", "t" => crate::fmt_time(v.pos));
                vec![v.set_grid(g)]
            }
            None => {
                v.msg = tr!("msg-no-tempo-tap-t-or-type");
                vec![]
            }
        },
        Action::ToggleSnap if v.aux.grid.is_none() => {
            v.msg = tr!("msg-no-tempo-grid-snapping-is-off");
            vec![]
        }
        Action::ToggleSnap => {
            // Beat -> bar -> off -> beat.
            match (v.aux.snap_on, v.aux.unit) {
                (true, SnapUnit::Beat) => v.aux.unit = SnapUnit::Bar,
                (true, _) => v.aux.snap_on = false,
                (false, _) => (v.aux.snap_on, v.aux.unit) = (true, SnapUnit::Beat),
            }
            v.msg = tr!("msg-snap", "mode" => snap_label(v));
            // Only the snap setting changes: an analysed grid stays auto (M7-07).
            let source = v.session.tempo.as_ref().and_then(|t| t.source.clone());
            v.store_grid();
            if let Some(t) = v.session.tempo.as_mut() {
                t.source = source;
            }
            vec![]
        }
        Action::Track(fwd) => {
            if let Some(m) = v.aux.nav.step(fwd) {
                v.msg = match m {
                    "no playlist" => tr!("msg-no-playlist"),
                    "last track" => tr!("msg-last-track"),
                    "first track" => tr!("msg-first-track"),
                    other => other.into(),
                };
            }
            vec![]
        }
        Action::SaveSession | Action::Quit => vec![],
    };
    Plan {
        commands,
        save: matches!(action, Action::SaveSession | Action::Quit),
        quit: action == Action::Quit,
    }
}

/// `beat`, `bar` or `off`.
pub fn snap_text(v: &View) -> &'static str {
    match (v.aux.snap_on, v.aux.unit) {
        (false, _) => "off",
        (true, SnapUnit::Bar) => "bar",
        (true, _) => "beat",
    }
}

/// `snap_text` in the current language.
fn snap_label(v: &View) -> String {
    match snap_text(v) {
        "off" => tr!("msg-snap-off"),
        "bar" => tr!("msg-snap-bar"),
        _ => tr!("msg-snap-beat"),
    }
}

/// A typed time (`83`, `1:23.5`, `a`, a marker name...) in source seconds.
fn typed_time(v: &View, s: &str) -> Result<f64, String> {
    let ctx = Ctx {
        duration: Time::from_secs(v.duration),
        session: Some(&v.session),
    };
    TimeRef::parse(s.trim())
        .map_err(|e| e.to_string())?
        .resolve(&ctx)
        .map(|c| c.value.secs())
        .map_err(|e| e.to_string())
}

/// Runs a prompt line the user finished (Enter): the commands it asks for.
pub fn commit(v: &mut View, p: Prompt) -> Vec<Command> {
    match p.kind {
        PromptKind::Trainer => {
            v.trainer_prompt(&p.buf);
            return vec![];
        }
        PromptKind::LoopRename => {
            v.rename_loop_commit(&p.buf);
            return vec![];
        }
        PromptKind::Practice => return v.practice_prompt(&p.buf),
        PromptKind::LoopBeats => return v.loop_beats(&p.buf),
        PromptKind::LoopMove => return v.move_loop(&p.buf),
        PromptKind::MarkerRename => {
            v.rename_marker_commit(&p.buf);
            return vec![];
        }
        _ => {}
    }
    if p.kind == PromptKind::Bpm {
        return match p.buf.trim().parse::<f64>() {
            Ok(b) if b.is_finite() && b > 0.0 => {
                let g = v.grid_with_bpm(b);
                v.msg = tr!("msg-tempo", "bpm" => format!("{:.2}", g.bpm()));
                vec![v.set_grid(g)]
            }
            _ => {
                v.msg = tr!("msg-bad-bpm");
                vec![]
            }
        };
    }
    if p.kind == PromptKind::Marker {
        let name = p.buf.trim();
        v.session
            .add_marker(v.pos, v.duration, (!name.is_empty()).then_some(name));
        v.msg = tr!("msg-marker-added");
        return vec![];
    }
    let t = match typed_time(v, &p.buf) {
        Ok(t) => t,
        Err(e) => {
            v.aux.marker_target = None;
            v.msg = tr!("msg-bad-time", "e" => e);
            return vec![];
        }
    };
    match p.kind {
        PromptKind::MarkerMove => {
            v.move_marker_commit(t);
            vec![]
        }
        PromptKind::A => v.point(true, t, false),
        PromptKind::B => v.point(false, t, false),
        _ => vec![Command::Seek {
            pos: Time::from_secs(t),
        }],
    }
}

/// One help row: the key, then what it does.
pub type HelpRow = (&'static str, &'static str);

/// The key help (SPEC-CLI-012 AC2): the map above, one key per row in topic groups, with the
/// alternatives for keys a terminal cannot deliver.
pub const HELP: &[(&str, &[HelpRow])] = &[
    (
        "tui-group-transport",
        &[
            ("space/PgDn", "tui-help-play-pause"),
            ("Enter/PgUp", "tui-help-play-from-last-start"),
            ("a", "tui-help-play-from-a-count-in"),
            ("Shift+Enter", "tui-help-play-from-a"),
            ("Home/End", "tui-help-start-end"),
            ("Left/Right", "tui-help-seek-2-s"),
            ("Shift+←/→", "tui-help-seek-10-s"),
        ],
    ),
    (
        "tui-group-loop",
        &[
            ("[", "tui-help-set-a"),
            ("]", "tui-help-set-b"),
            ("l", "tui-help-loop-on-off"),
            ("0", "tui-help-clear-loop"),
            ("{ }", "tui-help-type-a-or-b"),
            ("g", "tui-help-go-to-time"),
            ("N", "tui-help-loop-n-beats-from-a"),
            ("o", "tui-help-move-loop-by-n-beats"),
            ("Tab", "tui-help-select-a-b-whole-downbeat"),
            ("arrows", "tui-help-nudge-selection-ctrl-1-ms"),
            ("h/H", "tui-help-halve-double-loop"),
            ("S/Ctrl+L", "tui-help-save-loop"),
            ("1-9", "tui-help-recall-slot"),
            ("; '", "tui-help-prev-next-saved-loop"),
            ("W/X", "tui-help-rename-delete-saved-loop"),
        ],
    ),
    (
        "tui-group-markers",
        &[
            ("m", "tui-help-add-marker"),
            ("M", "tui-help-name-a-marker"),
            (", .", "tui-help-previous-next-marker"),
            ("Alt+1..9", "tui-help-go-to-marker"),
            ("x", "tui-help-delete-marker"),
            ("w", "tui-help-rename-it"),
            ("v", "tui-help-move-it"),
        ],
    ),
    (
        "tui-group-speed-pitch",
        &[
            ("- + =", "tui-help-speed-5-5"),
            ("< >", "tui-help-speed-1-1"),
            ("r", "tui-help-speed-100"),
            ("Alt+0", "tui-help-also-resets-speed"),
            ("Up/Down", "tui-help-pitch-1-semitone"),
            ("Shift+↑/↓", "tui-help-pitch-5-cents"),
            ("R or Alt+Up", "tui-help-reset-pitch"),
        ],
    ),
    (
        "tui-group-eq-and-mix",
        &[
            ("b", "tui-help-process-bypass-on-off"),
            ("e", "tui-help-eq-bypass-on-off"),
            ("! @ # $ % ^", "tui-help-eq-preset-1-6"),
            ("k", "tui-help-channel-mode-next"),
            ("z/Z", "tui-help-volume-1-1-db"),
            ("j/J", "tui-help-balance-10-10"),
            ("u/i", "tui-help-speed-50-75-toggle"),
            ("y", "tui-help-pitch-off-back-on"),
            ("Y", "tui-help-reset-song-settings"),
        ],
    ),
    (
        "tui-group-stems-cached-stems-only",
        &[
            ("f", "tui-help-mixer-mode-on-off"),
            ("Left/Right", "tui-help-mixer-select-stem"),
            ("Up/Down", "tui-help-mixer-gain-1-1-db"),
            ("m s", "tui-help-mixer-mute-solo"),
            ("0", "tui-help-mixer-reset-mix"),
            ("1-9", "tui-help-mixer-preset"),
        ],
    ),
    (
        "tui-group-tempo-grid",
        &[
            ("p", "tui-help-tap-tempo-playing"),
            ("P", "tui-help-type-bpm"),
            ("d", "tui-help-downbeat-at-playhead"),
            ("n", "tui-help-snap-beat-bar-off"),
            ("( )", "tui-help-halve-double-bpm"),
            ("D", "tui-help-clear-tempo"),
        ],
    ),
    (
        "tui-group-practice",
        &[
            ("T", "tui-help-trainer-start-stop"),
            ("t", "tui-help-its-settings-60-100-5-2"),
            ("C", "tui-help-count-in-pre-roll-on-off"),
            ("c", "tui-help-pre-2-gap-1b-count-4"),
            ("", "tui-help-beats-8-per-loop-every-on"),
        ],
    ),
    (
        "tui-group-session",
        &[
            ("Ctrl+N/P", "tui-help-next-previous-track"),
            ("s", "tui-help-save-session"),
            ("q or Ctrl+C", "tui-help-quit-and-save"),
            ("?", "tui-help-this-help"),
            ("Enter", "tui-help-accept-a-prompt"),
            ("Esc/Ctrl+C", "tui-help-cancel-a-prompt"),
            ("Times", "tui-help-83-1-23-5-or-a-marker-name"),
        ],
    ),
];
