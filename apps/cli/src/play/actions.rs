// SPDX-License-Identifier: GPL-3.0-or-later
//! The shared action set (SPEC-INPUT-001) as data: key -> `Action` -> engine commands.
//! `plan` is pure (no I/O), so every front end and test can reuse the names and the map.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use slowdown_engine::{Command, PlayState};
use slowdown_session::Session;
use slowdown_types::{LoopRegion, Pitch, Speed, Time, TimeRef};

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
    SaveSession,
    Quit,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PromptKind {
    Marker,
    A,
    B,
    Goto,
}

/// The text being typed on the prompt line.
pub struct Prompt {
    pub kind: PromptKind,
    pub buf: String,
}

impl PromptKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Marker => "marker name",
            Self::A => "A at",
            Self::B => "B at",
            Self::Goto => "go to",
        }
    }
}

/// Default key map (SPEC-GUI-020 where a terminal can deliver the key; SPEC-INPUT-011
/// pedals: PageDown toggles play, PageUp plays from the last start point).
pub fn from_key(k: KeyEvent) -> Option<Action> {
    let m = k.modifiers;
    let shift = m.contains(KeyModifiers::SHIFT);
    if m.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT) {
        // Terminals rarely deliver Ctrl+digit, so Alt+digit is the alternative.
        return match k.code {
            KeyCode::Char('c') if m.contains(KeyModifiers::CONTROL) => Some(Action::Quit),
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
        KeyCode::Char('m') => Action::AddMarker,
        KeyCode::Char(',') => Action::PrevMarker,
        KeyCode::Char('.') => Action::NextMarker,
        KeyCode::Char('-') => Action::SpeedStep(-5.0),
        KeyCode::Char('=') => Action::SpeedStep(5.0),
        KeyCode::Char('_') => Action::SpeedStep(-1.0),
        KeyCode::Char('+') => Action::SpeedStep(1.0),
        KeyCode::Char('r') => Action::SpeedReset,
        KeyCode::Char('R') => Action::PitchReset,
        KeyCode::Char('M') => Action::Prompt(PromptKind::Marker),
        KeyCode::Char('A') => Action::Prompt(PromptKind::A),
        KeyCode::Char('B') => Action::Prompt(PromptKind::B),
        KeyCode::Char('g') => Action::Prompt(PromptKind::Goto),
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
#[derive(Default)]
pub struct Aux {
    /// Speed and pitch commands sent whose `ParamsChanged` echo has not been read yet. The
    /// optimistic `View::speed`/`pitch` stay authoritative until it is zero.
    pub pending_params: u32,
    pub prompt: Option<Prompt>,
}

/// What `plan` asks the player to do besides sending commands.
#[derive(Debug, Default, PartialEq)]
pub struct Plan {
    pub commands: Vec<Command>,
    pub save: bool,
    pub quit: bool,
}

impl View {
    pub fn set_region(&mut self, p: f64, q: f64) -> Command {
        let (p, q, d) = (
            Time::from_secs(p),
            Time::from_secs(q),
            Time::from_secs(self.duration),
        );
        let r = LoopRegion::new(p, q, d).value;
        (self.a, self.b) = (Some(r.a().secs()), Some(r.b().secs()));
        (self.region, self.looping) = (Some(r), true);
        Command::SetLoop(Some(r))
    }

    /// Sets A or B (`snap` applies the tempo grid; typed times are not snapped).
    fn point(&mut self, is_a: bool, t: f64, _snap: bool) -> Vec<Command> {
        let (me, other) = if is_a {
            (&mut self.a, self.b)
        } else {
            (&mut self.b, self.a)
        };
        *me = Some(t);
        match other {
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
        Action::Seek(d) => seek(v.pos + d),
        Action::SetA => v.point(true, v.pos, true),
        Action::SetB => v.point(false, v.pos, true),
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
            v.aux.prompt = Some(Prompt {
                kind,
                buf: String::new(),
            });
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
            v.msg = format!("bad time: {e}");
            return vec![];
        }
    };
    match p.kind {
        PromptKind::A => v.point(true, t, false),
        PromptKind::B => v.point(false, t, false),
        _ => vec![Command::Seek {
            pos: Time::from_secs(t),
        }],
    }
}
