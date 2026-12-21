// SPDX-License-Identifier: GPL-3.0-or-later
//! Q6, SPEC-GUI-020: Qt key events to `control::Key` and the key map, with plain values (no
//! Qt event loop). The end-to-end case (a key sent to a window reaches the model, text fields
//! bypass the map, the help list opens) is `qml/pass/tst_keys.qml`.

use lento_control::{Action, Code, Key, Mods, UiAction};
use lento_gui_qt::keys::{Outcome, modifier as m, resolve, to_key};

const NONE: i32 = 0;
const KEY_SPACE: i32 = 0x20;
const KEY_PLUS: i32 = 0x2b;
const KEY_COMMA: i32 = 0x2c;
const KEY_MINUS: i32 = 0x2d;
const KEY_QUESTION: i32 = 0x3f;
const KEY_BRACKET_LEFT: i32 = 0x5b;
const KEY_UNDERSCORE: i32 = 0x5f;
const KEY_EQUAL: i32 = 0x3d;
const KEY_ESC: i32 = 0x0100_0000;
const KEY_TAB: i32 = 0x0100_0001;
const KEY_PAGE_DOWN: i32 = 0x0100_0017;
const KEY_F5: i32 = 0x0100_0034;
const KEY_F11: i32 = 0x0100_003a;
const KEY_LEFT: i32 = 0x0100_0012;
const fn digit(n: i32) -> i32 {
    0x30 + n
}
const fn letter(c: char) -> i32 {
    c as i32
}

fn key(code: Code, shift: bool, ctrl: bool, alt: bool) -> Key {
    Key::new(code, Mods { shift, ctrl, alt })
}

/// The cases of the egui adapter table (`apps/gui/tests/gui/keys.rs` / `keys.rs`), as Qt
/// reports them: Qt key codes, modifier bits, typed text.
#[test]
fn qt_events_become_control_keys() {
    let c = Code::Char;
    let cases: &[(i32, i32, &str, Option<Key>)] = &[
        (KEY_SPACE, NONE, " ", Some(Key::plain(c(' ')))),
        // Shift+= types `+` on a US layout: the shifted `=` of the map.
        (
            KEY_PLUS,
            m::SHIFT,
            "+",
            Some(key(c('='), true, false, false)),
        ),
        (KEY_EQUAL, NONE, "=", Some(Key::plain(c('=')))),
        // Shift+- is `_` to Qt.
        (
            KEY_UNDERSCORE,
            m::SHIFT,
            "_",
            Some(key(c('-'), true, false, false)),
        ),
        (KEY_MINUS, NONE, "-", Some(Key::plain(c('-')))),
        (
            letter('Z'),
            m::SHIFT,
            "Z",
            Some(key(c('z'), true, false, false)),
        ),
        (digit(5), NONE, "5", Some(Key::plain(c('5')))),
        (digit(1), m::CTRL, "", Some(key(c('1'), false, true, false))),
        (
            letter('O'),
            m::CTRL,
            "",
            Some(key(c('o'), false, true, false)),
        ),
        (
            KEY_COMMA,
            m::CTRL,
            "",
            Some(key(c(','), false, true, false)),
        ),
        (KEY_PAGE_DOWN, NONE, "", Some(Key::plain(Code::PageDown))),
        (
            KEY_LEFT,
            m::SHIFT,
            "",
            Some(key(Code::Left, true, false, false)),
        ),
        (KEY_ESC, NONE, "", Some(Key::plain(Code::Esc))),
        (KEY_TAB, NONE, "\t", Some(Key::plain(Code::Tab))),
        (KEY_F11, NONE, "", Some(Key::plain(Code::F(11)))),
        // AltGr+8 on a Swedish layout is `[`: Ctrl+Alt with the symbol typed.
        (
            KEY_BRACKET_LEFT,
            m::CTRL | m::ALT,
            "[",
            Some(Key::plain(c('['))),
        ),
        // Ctrl+Alt+letter stays a chord.
        (
            letter('A'),
            m::CTRL | m::ALT,
            "",
            Some(key(c('a'), false, true, true)),
        ),
        (KEY_F5, NONE, "", None),
        // A key without a Qt name the map knows (Key_unknown).
        (0x01ff_ffff, NONE, "", None),
    ];
    for &(k, mods, text, want) in cases {
        assert_eq!(to_key(k, mods, text), want, "key {k:#x} mods {mods:#x}");
    }
}

#[test]
fn bound_keys_resolve_to_actions_and_window_actions() {
    assert_eq!(
        resolve(KEY_SPACE, NONE, " "),
        Outcome::Act(Action::TogglePlay)
    );
    assert_eq!(
        resolve(KEY_PLUS, m::SHIFT, "+"),
        Outcome::Act(Action::SpeedStep(1.0))
    );
    assert_eq!(
        resolve(KEY_UNDERSCORE, m::SHIFT, "_"),
        Outcome::Act(Action::SpeedStep(-1.0))
    );
    assert_eq!(
        resolve(KEY_QUESTION, m::SHIFT, "?"),
        Outcome::Ui(UiAction::Help)
    );
    assert_eq!(
        resolve(KEY_COMMA, m::CTRL, ""),
        Outcome::Ui(UiAction::Settings)
    );
    assert_eq!(resolve(KEY_F5, NONE, ""), Outcome::Unbound);
    // Not a shortcut: plain `q`.
    assert_eq!(
        resolve(letter('X'), 0x0800_0000 | 0x0200_0000, ""),
        Outcome::Unbound
    );
}

/// Every row of the help table is a Fluent id pair the QML list can translate, as JSON.
#[test]
fn help_table_json_lists_every_group() {
    let j = lento_gui_qt::keys::help_json();
    assert!(
        j.starts_with("[{\"group\":\"") && j.ends_with("]}]"),
        "{j:.80}"
    );
    for (g, rows) in lento_control::gui_help() {
        assert!(j.contains(&format!("\"group\":\"{g}\"")));
        for (_, what) in rows {
            assert!(j.contains(&format!("\"what\":\"{what}\"")));
        }
    }
}

#[test]
fn super_chords_are_not_ours_and_held_toggles_do_not_repeat() {
    use lento_gui_qt::keys::resolve_repeat;
    assert_eq!(to_key(KEY_SPACE, 0x1000_0000, " "), None);
    assert_eq!(
        resolve_repeat(KEY_SPACE, NONE, " ", false),
        Outcome::Act(Action::TogglePlay)
    );
    assert_eq!(resolve_repeat(KEY_SPACE, NONE, " ", true), Outcome::Swallow);
    // A held speed key keeps stepping.
    assert_eq!(
        resolve_repeat(KEY_PLUS, m::SHIFT, "+", true),
        Outcome::Act(Action::SpeedStep(1.0))
    );
}
