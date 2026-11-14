// SPDX-License-Identifier: GPL-3.0-or-later
//! The terminal key map (crossterm keys -> `Action`) and the prompt line editor.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use slowdown_control::actions::{Action, Prompt, PromptKind, View, commit};
use slowdown_engine::Command;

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
