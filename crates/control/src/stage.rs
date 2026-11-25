// SPDX-License-Identifier: GPL-3.0-or-later
//! Stage mode state (M4-19, SPEC-GUI-003 `[v1]`): the sidebar and drawer are hidden and the
//! waveform, transport and readouts are drawn at about 2x. Nothing here touches the engine or
//! the saved `Shell`: the window draws the shell as closed while stage mode is on, so leaving
//! restores the previous layout exactly.

use lento_types::{Pitch, Speed};

use crate::shell::Shell;

/// Size of the controls in stage mode, logical px (GUI-003: at least 64).
pub const MIN_TARGET: f32 = 88.0;
/// The readout numerals, logical px (GUI-003: 32 to 72).
pub const NUMERAL: f32 = 64.0;
/// The loop name beside the numerals.
pub const LABEL: f32 = 32.0;

/// Whether stage mode is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Stage {
    pub on: bool,
}

impl Stage {
    /// `F11`: enters or leaves.
    pub fn toggle(&mut self) {
        self.on = !self.on;
    }

    /// `Esc`: leaves. True when it was on (the key was used).
    pub fn leave(&mut self) -> bool {
        std::mem::take(&mut self.on)
    }

    /// The shell to draw: closed while stage mode is on, otherwise as saved.
    pub fn shell(self, saved: Shell) -> Shell {
        if self.on {
            Shell {
                sidebar: false,
                drawer: false,
                ..saved
            }
        } else {
            saved
        }
    }
}

/// `75%` / `100%`, or `87.5%` for a fractional speed.
pub fn speed_text(s: Speed) -> String {
    let p = s.percent();
    if (p - p.round()).abs() < 0.05 {
        format!("{p:.0}%")
    } else {
        format!("{p:.1}%")
    }
}

/// `+2 st`, `-1 st -20 c`, `+30 c`, or `0 st`.
pub fn pitch_text(p: Pitch) -> String {
    match (p.semitones(), p.cents()) {
        (0, 0) => "0 st".to_string(),
        (st, 0) => format!("{st:+} st"),
        (0, c) => format!("{c:+} c"),
        (st, c) => format!("{st:+} st {c:+} c"),
    }
}

/// The name of the active saved loop, if any.
pub fn loop_name(session: &lento_session::Session) -> Option<&str> {
    let id = session.active_loop.as_deref()?;
    session
        .loops
        .iter()
        .find(|l| l.id == id)
        .map(|l| l.name.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_and_leave() {
        let mut s = Stage::default();
        assert!(!s.leave());
        s.toggle();
        assert!(s.on);
        assert!(s.leave());
        assert!(!s.on);
        s.toggle();
        s.toggle();
        assert!(!s.on);
    }

    #[test]
    fn shell_is_hidden_then_restored() {
        let saved = Shell {
            sidebar: true,
            drawer: true,
            ..Shell::default()
        };
        let mut s = Stage::default();
        assert_eq!(s.shell(saved), saved);
        s.toggle();
        let hidden = s.shell(saved);
        assert!(!hidden.sidebar && !hidden.drawer);
        s.leave();
        assert_eq!(s.shell(saved), saved);
    }

    #[test]
    fn sizes_follow_the_spec() {
        const { assert!(MIN_TARGET >= 64.0) };
        const { assert!(NUMERAL >= 32.0 && NUMERAL <= 72.0) };
    }

    #[test]
    fn readout_text() {
        assert_eq!(speed_text(Speed::from_percent(75.0).value), "75%");
        assert_eq!(speed_text(Speed::from_percent(87.5).value), "87.5%");
        assert_eq!(pitch_text(Pitch::from_cents(0).value), "0 st");
        assert_eq!(pitch_text(Pitch::from_cents(200).value), "+2 st");
        assert_eq!(pitch_text(Pitch::from_cents(-120).value), "-1 st -20 c");
        assert_eq!(pitch_text(Pitch::from_cents(30).value), "+30 c");
    }
}
