// SPDX-License-Identifier: GPL-3.0-or-later
//! Keyboard shortcuts (SPEC-GUI-020): Qt key events to `control::Key`, the key map, and the
//! help table for `qml/Help.qml`. One window-level filter (`cpp/keyfilter.cpp`) hands every
//! key press that no text field wants to `PlayerModel::handleKey`, which calls [`resolve`].
//! There is no per-action QML `Shortcut`.

use lento_control::{Action, Code, Key, Mods, UiAction, gui_help, gui_map, gui_ui};

/// `Qt::KeyboardModifier` bits (a `QKeyEvent::modifiers()` value).
pub mod modifier {
    pub const SHIFT: i32 = 0x0200_0000;
    pub const CTRL: i32 = 0x0400_0000;
    pub const ALT: i32 = 0x0800_0000;
    /// Super / Windows: never ours (Super+Space is the desktop's).
    pub const META: i32 = 0x1000_0000;
}

/// `Qt::Key` values that are not printable ASCII.
mod qt {
    pub const ESCAPE: i32 = 0x0100_0000;
    pub const TAB: i32 = 0x0100_0001;
    pub const BACKTAB: i32 = 0x0100_0002;
    pub const RETURN: i32 = 0x0100_0004;
    pub const ENTER: i32 = 0x0100_0005;
    pub const HOME: i32 = 0x0100_0010;
    pub const END: i32 = 0x0100_0011;
    pub const LEFT: i32 = 0x0100_0012;
    pub const UP: i32 = 0x0100_0013;
    pub const RIGHT: i32 = 0x0100_0014;
    pub const DOWN: i32 = 0x0100_0015;
    pub const PAGE_UP: i32 = 0x0100_0016;
    pub const PAGE_DOWN: i32 = 0x0100_0017;
    pub const F11: i32 = 0x0100_003a;
}

/// What a key press does.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Outcome {
    /// Not bound: the event goes on to the focused item.
    Unbound,
    Act(Action),
    Ui(UiAction),
    /// An auto-repeat of a toggle: consumed, nothing runs.
    Swallow,
}

/// A Qt key press as a `control::Key`; `None` for keys the map has no name for.
/// `key` is `QKeyEvent::key()`, `mods` its `modifiers()`, `text` its `text()`.
pub fn to_key(key: i32, mods: i32, text: &str) -> Option<Key> {
    if mods & modifier::META != 0 {
        return None;
    }
    let mut shift = mods & modifier::SHIFT != 0;
    let code = match key {
        qt::ESCAPE => Code::Esc,
        qt::TAB | qt::BACKTAB => {
            shift |= key == qt::BACKTAB;
            Code::Tab
        }
        qt::RETURN | qt::ENTER => Code::Enter,
        qt::HOME => Code::Home,
        qt::END => Code::End,
        qt::LEFT => Code::Left,
        qt::UP => Code::Up,
        qt::RIGHT => Code::Right,
        qt::DOWN => Code::Down,
        qt::PAGE_UP => Code::PageUp,
        qt::PAGE_DOWN => Code::PageDown,
        qt::F11 => Code::F(11),
        k => {
            let c = char::from_u32(u32::try_from(k).ok()?).filter(|c| (' '..='~').contains(c))?;
            // Qt reports the typed symbol: the shifted one of a US key is the plain key of
            // the map with Shift held (`_` is Shift+`-`, as the egui adapter's `Minus`).
            let (c, s) = match c {
                '+' => ('=', true),
                '_' => ('-', true),
                '<' => (',', true),
                '>' => ('.', true),
                '{' => ('[', true),
                '}' => (']', true),
                c => (c.to_ascii_lowercase(), false),
            };
            shift |= s;
            Code::Char(c)
        }
    };
    // AltGr arrives as Ctrl+Alt on some platforms: a symbol typed that way is the plain
    // symbol (Swedish AltGr+8 is `[`). Judged by the typed text, so Ctrl+Alt+letter stays.
    let symbol = matches!(code, Code::Char(c) if !c.is_ascii_alphanumeric() && c != ' ');
    let typed = text.chars().next().is_some_and(|c| !c.is_control());
    let alt = mods & modifier::ALT != 0;
    let ctrl = mods & modifier::CTRL != 0;
    let altgr = alt && ctrl && symbol && typed;
    Some(Key::new(
        code,
        Mods {
            shift,
            ctrl: ctrl && !altgr,
            alt: alt && !altgr,
        },
    ))
}

/// Whether holding the key may repeat the action (a held `=` keeps stepping the speed; a held
/// Space must not toggle play over and over).
fn repeats(a: Action) -> bool {
    matches!(
        a,
        Action::Seek(_) | Action::SpeedStep(_) | Action::PitchStep(_)
    )
}

/// What the key press `key` / `mods` / `text` is bound to.
pub fn resolve_repeat(key: i32, mods: i32, text: &str, repeat: bool) -> Outcome {
    match resolve(key, mods, text) {
        Outcome::Act(a) if repeat && !repeats(a) => Outcome::Swallow,
        o => o,
    }
}

/// The same for a first press (no auto-repeat).
pub fn resolve(key: i32, mods: i32, text: &str) -> Outcome {
    let Some(k) = to_key(key, mods, text) else {
        return Outcome::Unbound;
    };
    if let Some(a) = gui_map(k) {
        Outcome::Act(a)
    } else if let Some(u) = gui_ui(k) {
        Outcome::Ui(u)
    } else {
        Outcome::Unbound
    }
}

/// The name QML gets for a window-level action (`handleKey`'s result).
pub fn ui_name(u: UiAction) -> &'static str {
    match u {
        UiAction::Help => "help",
        UiAction::Open => "open",
        UiAction::Save => "save",
        UiAction::Settings => "settings",
        UiAction::ZoomLoop => "zoomLoop",
        UiAction::ZoomSong => "zoomSong",
        UiAction::ZoomIn => "zoomIn",
        UiAction::ZoomOut => "zoomOut",
        UiAction::ToggleFollow => "toggleFollow",
        UiAction::ToggleSidebar => "toggleSidebar",
        UiAction::ToggleDrawer => "toggleDrawer",
        UiAction::ToggleTrainerStrip => "toggleTrainerStrip",
        UiAction::Undo => "undo",
        UiAction::Redo => "redo",
        UiAction::TrainerConfirm => "trainerConfirm",
        UiAction::Export => "export",
        UiAction::ToggleStage => "toggleStage",
        UiAction::LeaveStage => "leaveStage",
    }
}

/// The help table as JSON for `Help.qml`: `[{"group": id, "rows": [{"keys": text, "what": id}]}]`
/// (`group` and `what` are Fluent ids, translated in QML with `Tr.t`).
pub fn help_json() -> String {
    let mut s = String::from("[");
    for (i, (group, rows)) in gui_help().iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&format!("{{\"group\":{},\"rows\":[", quote(group)));
        for (j, (keys, what)) in rows.iter().enumerate() {
            if j > 0 {
                s.push(',');
            }
            s.push_str(&format!(
                "{{\"keys\":{},\"what\":{}}}",
                quote(keys),
                quote(what)
            ));
        }
        s.push_str("]}");
    }
    s.push(']');
    s
}

fn quote(t: &str) -> String {
    let mut o = String::from("\"");
    for c in t.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if c.is_control() => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

unsafe extern "C" {
    fn lento_install_key_filter();
}

/// Install the window-level key filter on the application (once; later calls do nothing).
/// `PlayerModel` calls it when it is created, so any window with a model gets the keys.
pub fn install() {
    // SAFETY: takes no arguments; it only touches the application object, which exists once a
    // QML object is being created, and does nothing without one.
    unsafe { lento_install_key_filter() }
}
