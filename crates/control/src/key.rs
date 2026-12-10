// SPDX-License-Identifier: GPL-3.0-or-later
//! Toolkit-free keys and the terminal key map (SPEC-INPUT-001). Each frontend converts its
//! own key events into `Key`; the TUI map and the GUI map are two tables over the same
//! `Action`s.

use lento_engine::Command;

use crate::actions::{Action, Prompt, PromptKind, View, commit};
use crate::mixer::StemAction;

/// A key without its modifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Code {
    Char(char),
    Enter,
    Esc,
    Backspace,
    Tab,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    /// A function key (`F11`: stage mode).
    F(u8),
    /// Any key the frontend has no name for (it still closes the help overlay).
    Other,
}

/// Modifier keys held with the key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

impl Mods {
    pub const NONE: Mods = Mods {
        shift: false,
        ctrl: false,
        alt: false,
    };
}

/// A key press: what the frontends hand to the maps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    pub code: Code,
    pub mods: Mods,
}

impl Key {
    pub fn new(code: Code, mods: Mods) -> Self {
        Self { code, mods }
    }

    /// The key without modifiers.
    pub fn plain(code: Code) -> Self {
        Self::new(code, Mods::NONE)
    }
}

/// Default key map (SPEC-GUI-020 where a terminal can deliver the key; SPEC-INPUT-011
/// pedals: PageDown toggles play, PageUp plays from the last start point).
pub fn tui_map(k: Key) -> Option<Action> {
    let m = k.mods;
    let shift = m.shift;
    // AltGr arrives as Ctrl+Alt on many terminals, or as Alt (an ESC prefix) on some:
    // `[ ] { } @ \\ |` on Swedish and German layouts. A symbol with Alt has no binding of
    // its own, so it is the plain symbol.
    if let Code::Char(c) = k.code
        && m.alt
        && !c.is_ascii_alphanumeric()
    {
        return tui_map(Key::new(
            k.code,
            Mods {
                shift: m.shift,
                ..Mods::NONE
            },
        ));
    }
    if m.ctrl || m.alt {
        // Terminals rarely deliver Ctrl+digit, so Alt+digit is the alternative.
        return match k.code {
            Code::Char('c') if m.ctrl => Some(Action::Quit),
            Code::Char('l') if m.ctrl => Some(Action::SaveLoop),
            Code::Char('n') if m.ctrl => Some(Action::Track(true)),
            Code::Char('p') if m.ctrl => Some(Action::Track(false)),
            Code::Left => Some(Action::NudgeFine(-1.0)),
            Code::Right => Some(Action::NudgeFine(1.0)),
            Code::Char('0') => Some(Action::SpeedReset),
            Code::Char(c @ '1'..='9') => Some(Action::GotoMarker(c as u8 - b'0')),
            Code::Up => Some(Action::PitchReset),
            _ => None,
        };
    }
    Some(match k.code {
        Code::Char(' ') | Code::PageDown => Action::TogglePlay,
        Code::PageUp => Action::PlayFromLastStart,
        Code::Enter if shift => Action::PlayFromLoopStart,
        Code::Char('a') => Action::PlayFromLoopStart,
        Code::Enter => Action::PlayFromLastStart,
        Code::Home => Action::GoStart,
        Code::End => Action::GoEnd,
        Code::Left => Action::Seek(if shift { -10.0 } else { -2.0 }),
        Code::Right => Action::Seek(if shift { 10.0 } else { 2.0 }),
        Code::Up => Action::PitchStep(if shift { 5 } else { 100 }),
        Code::Down => Action::PitchStep(if shift { -5 } else { -100 }),
        Code::Char('[') => Action::SetA,
        Code::Char(']') => Action::SetB,
        Code::Char('l') => Action::ToggleLoop,
        Code::Char('0') => Action::ClearLoop,
        Code::Char(c @ '1'..='9') => Action::RecallSlot(c as u8 - b'0'),
        Code::Char('S') => Action::SaveLoop,
        // `<` `>` are the speed steps, so the saved-loop steps sit beside `l`.
        Code::Char(';') => Action::StepLoop(false),
        Code::Char('\'') => Action::StepLoop(true),
        Code::Char('W') => Action::RenameLoop,
        Code::Char('X') => Action::DeleteLoop,
        Code::Tab => Action::CycleSel,
        Code::Char('h') => Action::HalveLoop,
        Code::Char('H') => Action::DoubleLoop,
        Code::Char('N') => Action::Prompt(PromptKind::LoopBeats),
        Code::Char('o') => Action::Prompt(PromptKind::LoopMove),
        Code::Char('(') => Action::HalveBpm,
        Code::Char(')') => Action::DoubleBpm,
        Code::Char('D') => Action::ClearGrid,
        Code::Char('x') => Action::DeleteMarker,
        Code::Char('w') => Action::EditMarker(PromptKind::MarkerRename),
        Code::Char('v') => Action::EditMarker(PromptKind::MarkerMove),
        Code::Char('m') => Action::AddMarker,
        Code::Char(',') => Action::PrevMarker,
        Code::Char('.') => Action::NextMarker,
        Code::Char('-') => Action::SpeedStep(-5.0),
        Code::Char('=') => Action::SpeedStep(5.0),
        Code::Char('+') => Action::SpeedStep(5.0),
        Code::Char('<') => Action::SpeedStep(-1.0),
        Code::Char('>') => Action::SpeedStep(1.0),
        Code::Char('r') => Action::SpeedReset,
        Code::Char('R') => Action::PitchReset,
        Code::Char('M') => Action::Prompt(PromptKind::Marker),
        Code::Char('{') => Action::Prompt(PromptKind::A),
        Code::Char('}') => Action::Prompt(PromptKind::B),
        Code::Char('g') => Action::Prompt(PromptKind::Goto),
        // C is the GUI map's count-in toggle; c opens the practice settings.
        Code::Char(c) if crate::tui_mix::tui_mix(c).is_some() => {
            return crate::tui_mix::tui_mix_action(c);
        }
        Code::Char('f') => Action::Stem(StemAction::ToggleMode),
        Code::Char('T') => Action::ToggleTrainer,
        Code::Char('C') => Action::ToggleCount,
        Code::Char('t') => Action::Prompt(PromptKind::Trainer),
        Code::Char('c') => Action::Prompt(PromptKind::Practice),
        Code::Char('p') => Action::Tap,
        Code::Char('P') => Action::Prompt(PromptKind::Bpm),
        Code::Char('d') => Action::SetDownbeat,
        Code::Char('n') => Action::ToggleSnap,
        Code::Char('?') => Action::Help,
        Code::Char('s') => Action::SaveSession,
        Code::Char('q') => Action::Quit,
        _ => return None,
    })
}

/// The keys of the stem mixer while its mode is on (`f`); they take the arrows, `m`, `s`, `0`
/// and the digits from `tui_map`. Esc and `f` leave the mode.
pub fn mixer_map(k: Key) -> Option<Action> {
    if k.mods.ctrl || k.mods.alt {
        return None;
    }
    Some(Action::Stem(match k.code {
        Code::Left => StemAction::Prev,
        Code::Right | Code::Tab => StemAction::Next,
        Code::Up => StemAction::Gain(1.0),
        Code::Down => StemAction::Gain(-1.0),
        Code::Char('m') => StemAction::Mute,
        Code::Char('s') => StemAction::Solo,
        Code::Char('0') => StemAction::Reset,
        Code::Char(c @ '1'..='9') => StemAction::Preset(c as u8 - b'0'),
        Code::Esc | Code::Char('f') => StemAction::ToggleMode,
        _ => return None,
    }))
}

/// `tui_map`, with the mixer keys first while the mixer mode is on.
pub fn tui_map_in(v: &View, k: Key) -> Option<Action> {
    if v.aux.stems.as_ref().is_some_and(|m| m.active)
        && let Some(a) = mixer_map(k)
    {
        return Some(a);
    }
    tui_map(k)
}

/// Feeds a key to the open prompt: text edits it, Enter commits, Esc cancels.
pub fn prompt_key(v: &mut View, k: Key) -> Vec<Command> {
    let Some(p) = v.aux.prompt.as_mut() else {
        return vec![];
    };
    match k.code {
        Code::Esc => v.aux.prompt = None,
        Code::Char('c') if k.mods.ctrl => v.aux.prompt = None,
        Code::Backspace => _ = p.buf.pop(),
        Code::Char(c) if !k.mods.ctrl && p.buf.len() < 60 => {
            p.buf.push(c);
        }
        Code::Enter => {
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
