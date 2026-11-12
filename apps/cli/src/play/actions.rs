// SPDX-License-Identifier: GPL-3.0-or-later
//! The shared action set (SPEC-INPUT-001) as data: key -> `Action` -> engine commands.
//! `plan` is pure (no I/O), so every front end and test can reuse the names and the map.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use slowdown_engine::{Command, PlayState};
use slowdown_session::Session;
use slowdown_types::{LoopRegion, Pitch, Speed, Time};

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
    SaveSession,
    Quit,
}

impl Action {
    #[allow(dead_code)] // reused by the key help (M2-09c), MIDI and IPC maps
    /// The stable name used by key, MIDI and IPC maps (SPEC-INPUT-001).
    pub fn name(self) -> &'static str {
        match self {
            Action::TogglePlay => "toggle-play",
            Action::PlayFromLastStart => "play-from-last-start",
            Action::PlayFromLoopStart => "play-from-loop-start",
            Action::GoStart => "go-start",
            Action::GoEnd => "go-end",
            Action::Seek(_) => "seek",
            Action::SetA => "set-a",
            Action::SetB => "set-b",
            Action::ToggleLoop => "toggle-loop",
            Action::ClearLoop => "clear-loop",
            Action::AddMarker => "add-marker",
            Action::PrevMarker => "prev-marker",
            Action::NextMarker => "next-marker",
            Action::GotoMarker(_) => "goto-marker",
            Action::SpeedStep(_) => "speed-step",
            Action::SpeedReset => "speed-reset",
            Action::PitchStep(_) => "pitch-step",
            Action::PitchReset => "pitch-reset",
            Action::SaveSession => "save-session",
            Action::Quit => "quit",
        }
    }
}

/// Default key map (SPEC-GUI-020 where a terminal can deliver the key; SPEC-INPUT-011
/// pedals: PageDown toggles play, PageUp plays from the last start point).
pub fn from_key(k: KeyEvent) -> Option<Action> {
    let shift = k.modifiers.contains(KeyModifiers::SHIFT);
    if k.modifiers.contains(KeyModifiers::CONTROL) {
        return matches!(k.code, KeyCode::Char('c')).then_some(Action::Quit);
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
        KeyCode::Char('a' | '[') => Action::SetA,
        KeyCode::Char('b' | ']') => Action::SetB,
        KeyCode::Char('l') => Action::ToggleLoop,
        KeyCode::Char('0') => Action::ClearLoop,
        KeyCode::Char('m') => Action::AddMarker,
        KeyCode::Char(',') => Action::PrevMarker,
        KeyCode::Char('.') => Action::NextMarker,
        KeyCode::Char(c @ '1'..='9') => Action::GotoMarker(c as u8 - b'0'),
        KeyCode::Char('-') => Action::SpeedStep(-5.0),
        KeyCode::Char('=') => Action::SpeedStep(5.0),
        KeyCode::Char('_') => Action::SpeedStep(-1.0),
        KeyCode::Char('+') => Action::SpeedStep(1.0),
        KeyCode::Char('r') => Action::SpeedReset,
        KeyCode::Char('R') => Action::PitchReset,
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
        Action::PlayFromLoopStart if v.region.is_some() => vec![Command::PlayFromA],
        Action::PlayFromLoopStart | Action::GoStart => seek(0.0),
        Action::GoEnd => seek(v.duration),
        Action::Seek(d) => seek(v.pos + d),
        Action::SetA => {
            v.a = Some(v.pos);
            match v.b {
                Some(b) => vec![v.set_region(v.pos, b)],
                None => {
                    v.msg = "A set; set B to start the loop".into();
                    vec![]
                }
            }
        }
        Action::SetB => {
            v.b = Some(v.pos);
            match v.a {
                Some(a) => vec![v.set_region(a, v.pos)],
                None => {
                    v.msg = "B set; set A to start the loop".into();
                    vec![]
                }
            }
        }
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
            vec![Command::SetSpeed(v.speed.ratio())]
        }
        Action::SpeedReset => {
            v.speed = Speed::NORMAL;
            vec![Command::SetSpeed(1.0)]
        }
        Action::PitchStep(c) => {
            v.pitch = Pitch::from_cents(v.pitch.total_cents() + c).value;
            vec![v.pitch_cmd()]
        }
        Action::PitchReset => {
            v.pitch = Pitch::ZERO;
            vec![v.pitch_cmd()]
        }
        Action::SaveSession | Action::Quit => vec![],
    };
    Plan {
        commands,
        save: matches!(action, Action::SaveSession | Action::Quit),
        quit: action == Action::Quit,
    }
}
