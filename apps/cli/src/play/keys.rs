// SPDX-License-Identifier: GPL-3.0-or-later
//! The crossterm -> `control::Key` adapter. The key maps themselves live in `slowdown-control`.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use slowdown_control::key::{self, Code, Key, Mods};
use slowdown_control::{Action, View};
use slowdown_engine::Command;

/// Converts a terminal key event; keys without a name become `Code::Other`.
pub fn to_key(k: KeyEvent) -> Key {
    let code = match k.code {
        KeyCode::Char(c) => Code::Char(c),
        KeyCode::Enter => Code::Enter,
        KeyCode::Esc => Code::Esc,
        KeyCode::Backspace => Code::Backspace,
        KeyCode::Tab => Code::Tab,
        KeyCode::Left => Code::Left,
        KeyCode::Right => Code::Right,
        KeyCode::Up => Code::Up,
        KeyCode::Down => Code::Down,
        KeyCode::Home => Code::Home,
        KeyCode::End => Code::End,
        KeyCode::PageUp => Code::PageUp,
        KeyCode::PageDown => Code::PageDown,
        _ => Code::Other,
    };
    let m = k.modifiers;
    let mods = Mods {
        shift: m.contains(KeyModifiers::SHIFT),
        ctrl: m.contains(KeyModifiers::CONTROL),
        alt: m.contains(KeyModifiers::ALT),
    };
    Key::new(code, mods)
}

pub fn from_key(k: KeyEvent) -> Option<Action> {
    key::tui_map(to_key(k))
}

pub fn prompt_key(v: &mut View, k: KeyEvent) -> Vec<Command> {
    key::prompt_key(v, to_key(k))
}
