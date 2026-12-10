// SPDX-License-Identifier: GPL-3.0-or-later
//! The TUI key map as a table (SPEC-INPUT-001, SPEC-INPUT-011): one row per binding.

use crate::actions::{Action, PromptKind};
use crate::key::{Code, Key, Mods, tui_map, tui_map_in};
use lento_types::{Pitch, Speed};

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
        (
            ch('f'),
            Some(Action::Stem(crate::mixer::StemAction::ToggleMode)),
        ),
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

#[test]
#[allow(clippy::unwrap_used)]
fn stem_mixer_keys_apply_only_in_mixer_mode() {
    use crate::mixer::{Mixer, StemAction as S};
    let mut v = crate::session::new_view(Default::default(), Speed::NORMAL, Pitch::ZERO);
    let k = |c| Key::plain(c);
    assert_eq!(tui_map_in(&v, k(Code::Left)), tui_map(k(Code::Left)));
    v.aux.stems = Some(Mixer::new(vec!["a".into(), "b".into(), "c".into()]));
    assert_eq!(tui_map_in(&v, k(Code::Left)), tui_map(k(Code::Left)));
    v.aux.stems.as_mut().unwrap().active = true;
    let want = [
        (Code::Left, S::Prev),
        (Code::Right, S::Next),
        (Code::Up, S::Gain(1.0)),
        (Code::Down, S::Gain(-1.0)),
        (Code::Char('m'), S::Mute),
        (Code::Char('s'), S::Solo),
        (Code::Char('0'), S::Reset),
        (Code::Char('3'), S::Preset(3)),
        (Code::Esc, S::ToggleMode),
        (Code::Char('f'), S::ToggleMode),
    ];
    for (c, a) in want {
        assert_eq!(tui_map_in(&v, k(c)), Some(Action::Stem(a)), "{c:?}");
    }
    // Other keys still reach the normal map; Tab is no mixer alias (SPEC-CLI-012 AC6).
    assert_eq!(tui_map_in(&v, ch('q')), tui_map(ch('q')));
    assert_eq!(tui_map_in(&v, k(Code::Tab)), tui_map(k(Code::Tab)));
}
