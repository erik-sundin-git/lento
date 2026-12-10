// SPDX-License-Identifier: GPL-3.0-or-later
//! The crossterm -> `control::Key` adapter. The key maps themselves live in `lento-control`.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use lento_control::key::{self, Code, Key, Mods};
use lento_control::{Action, View};
use lento_engine::Command;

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

#[cfg(test)]
pub fn from_key(k: KeyEvent) -> Option<Action> {
    key::tui_map(to_key(k))
}

pub fn prompt_key(v: &mut View, k: KeyEvent) -> Vec<Command> {
    key::prompt_key(v, to_key(k))
}

/// `from_key`, with the stem mixer's keys first while its mode is on.
pub fn from_key_in(v: &View, k: KeyEvent) -> Option<Action> {
    key::tui_map_in(v, to_key(k))
}
