// SPDX-License-Identifier: GPL-3.0-or-later
//! The shared action set (SPEC-INPUT-001) as data: key -> `Action` -> engine commands.
//! `plan` is pure (no I/O), so every front end and test can reuse the names and the map.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use slowdown_engine::{Command, PlayState};
use slowdown_session::Session;
use slowdown_types::{LoopRegion, Pitch, SnapUnit, Speed, TempoGrid, Time, TimeRef, tap_tempo};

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
    /// Count-in and pre-roll off / back on.
    ToggleCount,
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
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PromptKind {
    Bpm,
    Marker,
    A,
    B,
    Goto,
    /// Practice settings: `pre 2 gap 1b count 4 beats 8 every on`.
    Practice,
    /// Loop N beats from A.
    LoopBeats,
    /// Move the whole loop by N beats, bars or seconds.
    LoopMove,
    MarkerRename,
    MarkerMove,
}

/// The text being typed on the prompt line.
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
            Self::Practice => "pre/gap/count/beats/every",
            Self::LoopBeats => "loop beats",
            Self::LoopMove => "move loop by (8, -2, 1bar, 1.5s)",
            Self::MarkerRename => "rename marker",
            Self::MarkerMove => "move marker to",
        }
    }
}

/// Default key map (SPEC-GUI-020 where a terminal can deliver the key; SPEC-INPUT-011
/// pedals: PageDown toggles play, PageUp plays from the last start point).
pub fn from_key(k: KeyEvent) -> Option<Action> {
    let m = k.modifiers;
    let shift = m.contains(KeyModifiers::SHIFT);
    // AltGr arrives as Ctrl+Alt on many terminals, or as Alt (an ESC prefix) on some:
    // `[ ] { } @ \\ |` on Swedish and German layouts. A symbol with Alt has no binding of
    // its own, so it is the plain symbol.
    if let KeyCode::Char(c) = k.code
        && m.contains(KeyModifiers::ALT)
        && !c.is_ascii_alphanumeric()
    {
        return from_key(KeyEvent::new(k.code, m & KeyModifiers::SHIFT));
    }
    if m.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
        // Terminals rarely deliver Ctrl+digit, so Alt+digit is the alternative.
        return match k.code {
            KeyCode::Char('c') if m.contains(KeyModifiers::CONTROL) => Some(Action::Quit),
            KeyCode::Left => Some(Action::NudgeFine(-1.0)),
            KeyCode::Right => Some(Action::NudgeFine(1.0)),
            KeyCode::Char('0') => Some(Action::SpeedReset),
            KeyCode::Char(c @ '1'..='9') => Some(Action::GotoMarker(c as u8 - b'0')),
            KeyCode::Up => Some(Action::PitchReset),
            _ => None,
        };
    }
    Some(match k.code {
        KeyCode::Char(' ') | KeyCode::PageDown => Action::TogglePlay,
        KeyCode::PageUp => Action::PlayFromLastStart,
        KeyCode::Enter if shift => Action::PlayFromLoopStart,
        KeyCode::Char('a') => Action::PlayFromLoopStart,
        KeyCode::Enter => Action::PlayFromLastStart,
        KeyCode::Home => Action::GoStart,
        KeyCode::End => Action::GoEnd,
        KeyCode::Left => Action::Seek(if shift { -10.0 } else { -2.0 }),
        KeyCode::Right => Action::Seek(if shift { 10.0 } else { 2.0 }),
        KeyCode::Up => Action::PitchStep(if shift { 5 } else { 100 }),
        KeyCode::Down => Action::PitchStep(if shift { -5 } else { -100 }),
        KeyCode::Char('[') => Action::SetA,
        KeyCode::Char(']') => Action::SetB,
        KeyCode::Char('l') => Action::ToggleLoop,
        KeyCode::Char('0') => Action::ClearLoop,
        KeyCode::Tab => Action::CycleSel,
        KeyCode::Char('h') => Action::HalveLoop,
        KeyCode::Char('H') => Action::DoubleLoop,
        KeyCode::Char('N') => Action::Prompt(PromptKind::LoopBeats),
        KeyCode::Char('o') => Action::Prompt(PromptKind::LoopMove),
        KeyCode::Char('(') => Action::HalveBpm,
        KeyCode::Char(')') => Action::DoubleBpm,
        KeyCode::Char('D') => Action::ClearGrid,
        KeyCode::Char('x') => Action::DeleteMarker,
        KeyCode::Char('w') => Action::EditMarker(PromptKind::MarkerRename),
        KeyCode::Char('v') => Action::EditMarker(PromptKind::MarkerMove),
        KeyCode::Char('m') => Action::AddMarker,
        KeyCode::Char(',') => Action::PrevMarker,
        KeyCode::Char('.') => Action::NextMarker,
        KeyCode::Char('-') => Action::SpeedStep(-5.0),
        KeyCode::Char('=') => Action::SpeedStep(5.0),
        KeyCode::Char('+') => Action::SpeedStep(5.0),
        KeyCode::Char('<') => Action::SpeedStep(-1.0),
        KeyCode::Char('>') => Action::SpeedStep(1.0),
        KeyCode::Char('r') => Action::SpeedReset,
        KeyCode::Char('R') => Action::PitchReset,
        KeyCode::Char('M') => Action::Prompt(PromptKind::Marker),
        KeyCode::Char('{') => Action::Prompt(PromptKind::A),
        KeyCode::Char('}') => Action::Prompt(PromptKind::B),
        KeyCode::Char('g') => Action::Prompt(PromptKind::Goto),
        // C is the GUI map's count-in toggle; c opens the practice settings.
        // b/B and e/E stay free for bypass and EQ (SPEC-GUI-020; SPEC-CLI-012 AC2).
        KeyCode::Char('C') => Action::ToggleCount,
        KeyCode::Char('c') => Action::Prompt(PromptKind::Practice),
        KeyCode::Char('p') => Action::Tap,
        KeyCode::Char('P') => Action::Prompt(PromptKind::Bpm),
        KeyCode::Char('d') => Action::SetDownbeat,
        KeyCode::Char('n') => Action::ToggleSnap,
        KeyCode::Char('?') => Action::Help,
        KeyCode::Char('s') => Action::SaveSession,
        KeyCode::Char('q') => Action::Quit,
        _ => return None,
    })
}

/// What the player knows between ticks. Loop, speed and pitch are tracked here as they are
/// commanded, so planning never waits on the engine.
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
    pub pr: super::train::Pr,
    /// What the arrow keys nudge (Tab).
    pub sel: super::loopkeys::Sel,
    /// The marker the open rename or move prompt is for.
    pub marker_target: Option<String>,
    /// After a seek: the expected playhead and the clock until which an engine position far
    /// from it is stale (sent before the seek was applied).
    pub hold_pos: Option<(f64, f64)>,
    /// After a loop command: the expected (region, looping) and the clock until which an
    /// engine loop echo that differs is stale (it answers an earlier command).
    pub hold_loop: Option<(Option<LoopRegion>, bool, f64)>,
    /// Opt-in key trace for bug reports (`SLOWDOWN_TRACE=<file>`), UI thread only.
    pub trace: Option<std::fs::File>,
}

impl Aux {
    /// Opens the trace file named by `SLOWDOWN_TRACE` (appending); off when unset.
    pub fn open_trace() -> Option<std::fs::File> {
        let path = std::env::var_os("SLOWDOWN_TRACE")?;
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
            pr: super::train::Pr::default(),
            sel: super::loopkeys::Sel::None,
            marker_target: None,
            hold_pos: None,
            hold_loop: None,
            trace: None,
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
                self.msg = "new loop: A set, set B with ]".into();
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
            Some(o) if is_a => vec![self.set_region(t, o)],
            Some(o) => vec![self.set_region(o, t)],
            None => {
                self.msg = format!(
                    "{} set; set {} to start the loop",
                    if is_a { "A" } else { "B" },
                    if is_a { "B" } else { "A" }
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
            return self.set_region(p, q);
        };
        // Unknown while the song loads: `dur()` keeps the loop at the points asked for.
        let r = g
            .snap_loop(Time::from_secs(p), Time::from_secs(q), u, self.dur())
            .value;
        self.set_region(r.a().secs(), r.b().secs())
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
                self.msg = "no such marker".into();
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
        Action::Seek(d) if v.aux.sel != super::loopkeys::Sel::None => {
            // Arrows move the selection: 10 ms, Shift 100 ms (SPEC-GUI-020).
            v.nudge(d.signum(), if d.abs() > 5.0 { 0.1 } else { 0.01 })
        }
        Action::Seek(d) => seek(v.pos + d),
        Action::NudgeFine(s) if v.aux.sel != super::loopkeys::Sel::None => v.nudge(s, 0.001),
        Action::NudgeFine(_) => {
            v.msg = "Tab selects what to nudge".into();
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
            v.msg = "no loop: set A and B first".into();
            vec![]
        }
        Action::ClearLoop => {
            (v.a, v.b, v.region, v.looping) = (None, None, None, false);
            vec![Command::SetLoop(None)]
        }
        Action::AddMarker => {
            v.session.add_marker(v.pos, v.duration, None);
            v.msg = "marker added".into();
            vec![]
        }
        Action::PrevMarker => v.marker_seek(v.session.prev_marker(v.pos)),
        Action::NextMarker => v.marker_seek(v.session.next_marker(v.pos)),
        Action::GotoMarker(n) => v.marker_seek(v.session.marker_number(usize::from(n))),
        Action::SpeedStep(d) => {
            v.speed = Speed::from_percent(v.speed.percent() + d).value;
            v.aux.pending_params += 1;
            v.msg = format!("speed {:.0}% ({d:+})", v.speed.percent());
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
        Action::PitchReset => {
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
        Action::ToggleCount => v.toggle_count(),
        Action::Help => {
            v.aux.help = true;
            v.aux.help_scroll = 0;
            vec![]
        }
        Action::Tap if v.state != PlayState::Playing => {
            v.msg = "tap tempo while playing".into();
            vec![]
        }
        Action::Tap => {
            let c = v.aux.clock;
            v.aux.taps.push(c);
            v.aux.taps.drain(..v.aux.taps.len().saturating_sub(32));
            match tap_tempo(&v.aux.taps, v.speed) {
                Some(bpm) => {
                    let g = v.grid_with_bpm(bpm);
                    v.msg = format!("tempo {:.2} bpm", g.bpm());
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
                    v.msg = format!("tap {n} (4 needed)");
                    vec![]
                }
            }
        }
        Action::SetDownbeat => match v.aux.grid {
            Some(mut g) => {
                g.downbeat = Time::from_secs(v.pos);
                v.msg = format!("downbeat at {}", super::fmt_time(v.pos));
                vec![v.set_grid(g)]
            }
            None => {
                v.msg = "no tempo: tap (t) or type (T) a BPM first".into();
                vec![]
            }
        },
        Action::ToggleSnap if v.aux.grid.is_none() => {
            v.msg = "no tempo grid: snapping is off".into();
            vec![]
        }
        Action::ToggleSnap => {
            // Beat -> bar -> off -> beat.
            match (v.aux.snap_on, v.aux.unit) {
                (true, SnapUnit::Beat) => v.aux.unit = SnapUnit::Bar,
                (true, _) => v.aux.snap_on = false,
                (false, _) => (v.aux.snap_on, v.aux.unit) = (true, SnapUnit::Beat),
            }
            v.msg = format!("snap: {}", snap_text(v));
            v.store_grid();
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

/// Feeds a key to the open prompt: text edits it, Enter commits, Esc cancels.
pub fn prompt_key(v: &mut View, k: KeyEvent) -> Vec<Command> {
    let Some(p) = v.aux.prompt.as_mut() else {
        return vec![];
    };
    match k.code {
        KeyCode::Esc => v.aux.prompt = None,
        KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => v.aux.prompt = None,
        KeyCode::Backspace => _ = p.buf.pop(),
        KeyCode::Char(c) if !k.modifiers.contains(KeyModifiers::CONTROL) && p.buf.len() < 60 => {
            p.buf.push(c);
        }
        KeyCode::Enter => {
            let p = v.aux.prompt.take().unwrap_or(Prompt {
                kind: PromptKind::Goto,
                buf: String::new(),
            });
            return commit(v, p);
        }
        _ => {}
    }
    vec![]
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

fn commit(v: &mut View, p: Prompt) -> Vec<Command> {
    match p.kind {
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
                v.msg = format!("tempo {:.2} bpm", g.bpm());
                vec![v.set_grid(g)]
            }
            _ => {
                v.msg = "bad BPM".into();
                vec![]
            }
        };
    }
    if p.kind == PromptKind::Marker {
        let name = p.buf.trim();
        v.session
            .add_marker(v.pos, v.duration, (!name.is_empty()).then_some(name));
        v.msg = "marker added".into();
        return vec![];
    }
    let t = match typed_time(v, &p.buf) {
        Ok(t) => t,
        Err(e) => {
            v.aux.marker_target = None;
            v.msg = format!("bad time: {e}");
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
        "Transport",
        &[
            ("space/PgDn", "play-pause"),
            ("Enter/PgUp", "play from last start"),
            ("a", "play from A, count-in"),
            ("Shift+Enter", "play from A"),
            ("Home/End", "start/end"),
            ("Left/Right", "seek 2 s"),
            ("Shift+←/→", "seek 10 s"),
        ],
    ),
    (
        "Loop",
        &[
            ("[", "set A"),
            ("]", "set B"),
            ("l", "loop on/off"),
            ("0", "clear loop"),
            ("{ }", "type A or B"),
            ("g", "go to time"),
            ("N", "loop N beats from A"),
            ("o", "move loop by N beats"),
            ("Tab", "select A/B/whole/downbeat"),
            ("arrows", "nudge selection, Ctrl 1 ms"),
            ("h/H", "halve/double loop"),
        ],
    ),
    (
        "Markers",
        &[
            ("m", "add marker"),
            ("M", "name a marker"),
            (", .", "previous/next marker"),
            ("Alt+1..9", "go to marker"),
            ("x", "delete marker"),
            ("w", "rename it"),
            ("v", "move it"),
        ],
    ),
    (
        "Speed & pitch",
        &[
            ("- + =", "speed -5/+5 %"),
            ("< >", "speed -1/+1 %"),
            ("r", "speed 100%"),
            ("Alt+0", "also resets speed"),
            ("Up/Down", "pitch +/-1 semitone"),
            ("Shift+↑/↓", "pitch 5 cents"),
            ("R or Alt+Up", "reset pitch"),
        ],
    ),
    (
        "Tempo grid",
        &[
            ("p", "tap tempo (playing)"),
            ("P", "type BPM"),
            ("d", "downbeat at playhead"),
            ("n", "snap beat/bar/off"),
            ("( )", "halve/double BPM"),
            ("D", "clear tempo"),
        ],
    ),
    (
        "Practice",
        &[
            ("C", "count-in/pre-roll on/off"),
            ("c", "pre 2  gap 1b  count 4"),
            ("", "beats 8 (per loop) every on"),
        ],
    ),
    (
        "Session",
        &[
            ("s", "save session"),
            ("q or Ctrl+C", "quit and save"),
            ("?", "this help"),
            ("Enter", "accept a prompt"),
            ("Esc/Ctrl+C", "cancel a prompt"),
            ("Times", "83, 1:23.5 or a marker name"),
        ],
    ),
];
