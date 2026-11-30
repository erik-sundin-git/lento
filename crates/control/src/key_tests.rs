// SPDX-License-Identifier: GPL-3.0-or-later
//! The TUI key map as a table (SPEC-INPUT-001, SPEC-INPUT-011): one row per binding.

use crate::actions::{Action, PromptKind};
use crate::key::{Code, Key, Mods, tui_map};

const SHIFT: Mods = Mods {
    shift: true,
    ctrl: false,
    alt: false,
};
const CTRL: Mods = Mods {
    shift: false,
    ctrl: true,
    alt: false,
};
const ALT: Mods = Mods {
    shift: false,
    ctrl: false,
    alt: true,
};
const CTRL_ALT: Mods = Mods {
    shift: false,
    ctrl: true,
    alt: true,
};

fn ch(c: char) -> Key {
    Key::plain(Code::Char(c))
}

#[test]
fn tui_bindings_are_unchanged() {
    use Action::*;
    use PromptKind as P;
    let table: Vec<(Key, Option<Action>)> = vec![
        (ch(' '), Some(TogglePlay)),
        (Key::plain(Code::PageDown), Some(TogglePlay)),
        (Key::plain(Code::PageUp), Some(PlayFromLastStart)),
        (Key::plain(Code::Enter), Some(PlayFromLastStart)),
        (Key::new(Code::Enter, SHIFT), Some(PlayFromLoopStart)),
        (ch('a'), Some(PlayFromLoopStart)),
        (Key::plain(Code::Home), Some(GoStart)),
        (Key::plain(Code::End), Some(GoEnd)),
        (Key::plain(Code::Left), Some(Seek(-2.0))),
        (Key::new(Code::Right, SHIFT), Some(Seek(10.0))),
        (Key::plain(Code::Up), Some(PitchStep(100))),
        (Key::new(Code::Down, SHIFT), Some(PitchStep(-5))),
        (ch('['), Some(SetA)),
        (ch(']'), Some(SetB)),
        (ch('l'), Some(ToggleLoop)),
        (ch('0'), Some(ClearLoop)),
        (Key::plain(Code::Tab), Some(CycleSel)),
        (Key::new(Code::Left, CTRL), Some(NudgeFine(-1.0))),
        (Key::new(Code::Right, CTRL), Some(NudgeFine(1.0))),
        (ch('h'), Some(HalveLoop)),
        (ch('H'), Some(DoubleLoop)),
        (ch('N'), Some(Prompt(P::LoopBeats))),
        (ch('o'), Some(Prompt(P::LoopMove))),
        (ch('('), Some(HalveBpm)),
        (ch(')'), Some(DoubleBpm)),
        (ch('D'), Some(ClearGrid)),
        (ch('x'), Some(DeleteMarker)),
        (ch('w'), Some(EditMarker(P::MarkerRename))),
        (ch('v'), Some(EditMarker(P::MarkerMove))),
        (ch('m'), Some(AddMarker)),
        (ch(','), Some(PrevMarker)),
        (ch('.'), Some(NextMarker)),
        (ch('-'), Some(SpeedStep(-5.0))),
        (ch('='), Some(SpeedStep(5.0))),
        (ch('+'), Some(SpeedStep(5.0))),
        (ch('<'), Some(SpeedStep(-1.0))),
        (ch('>'), Some(SpeedStep(1.0))),
        (ch('r'), Some(SpeedReset)),
        (ch('R'), Some(PitchReset)),
        (ch('M'), Some(Prompt(P::Marker))),
        (ch('{'), Some(Prompt(P::A))),
        (ch('}'), Some(Prompt(P::B))),
        (ch('g'), Some(Prompt(P::Goto))),
        (ch('C'), Some(ToggleCount)),
        (ch('c'), Some(Prompt(P::Practice))),
        (ch('p'), Some(Tap)),
        (ch('P'), Some(Prompt(P::Bpm))),
        (ch('d'), Some(SetDownbeat)),
        (ch('n'), Some(ToggleSnap)),
        (ch('?'), Some(Help)),
        (ch('s'), Some(SaveSession)),
        (ch('q'), Some(Quit)),
        (Key::new(Code::Char('c'), CTRL), Some(Quit)),
        (Key::new(Code::Char('3'), ALT), Some(GotoMarker(3))),
        (Key::new(Code::Char('0'), ALT), Some(SpeedReset)),
        (Key::new(Code::Up, ALT), Some(PitchReset)),
        // AltGr symbols are the plain symbols (Ctrl+Alt, or Alt on some terminals).
        (Key::new(Code::Char('['), CTRL_ALT), Some(SetA)),
        (Key::new(Code::Char('}'), ALT), Some(Prompt(P::B))),
        // Saved loops and the trainer (M3-16).
        (ch('S'), Some(SaveLoop)),
        (Key::new(Code::Char('l'), CTRL), Some(SaveLoop)),
        (ch('1'), Some(RecallSlot(1))),
        (ch('9'), Some(RecallSlot(9))),
        (ch(';'), Some(StepLoop(false))),
        (ch('\''), Some(StepLoop(true))),
        (ch('W'), Some(RenameLoop)),
        (ch('X'), Some(DeleteLoop)),
        (ch('T'), Some(ToggleTrainer)),
        (ch('t'), Some(Prompt(P::Trainer))),
        // Terminal volume and reset song (M4-22; `f` is "follow" in the GUI).
        (
            ch('z'),
            Some(Action::Mix(crate::mix::MixAction::VolumeStep(-1.0))),
        ),
        (ch('Y'), Some(Action::Mix(crate::mix::MixAction::ResetSong))),
        // Unbound.
        (ch('Q'), None),
        (
            ch('b'),
            Some(Action::Mix(crate::mix::MixAction::ToggleBypass)),
        ),
        (Key::plain(Code::Other), None),
        (Key::new(Code::Char('x'), CTRL), None),
    ];
    for (k, want) in table {
        assert_eq!(tui_map(k), want, "{k:?}");
    }
}
