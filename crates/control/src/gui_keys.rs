// SPDX-License-Identifier: GPL-3.0-or-later
//! The GUI key map (SPEC-GUI-020 `[MVP]` rows, SPEC-INPUT-011 pedals). One table feeds both
//! the lookup (`gui_map`, `gui_ui`) and the help overlay (`gui_help`), so they cannot drift.

use crate::actions::Action;
use crate::key::{Code, Key, Mods};

/// Window-level things a key can do that are not player `Action`s.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiAction {
    Open,
    Save,
    Settings,
    /// Zoom to the loop (to the song when there is none).
    ZoomLoop,
    ZoomSong,
    /// Zoom in / out about the playhead (`Ctrl+=` / `Ctrl+-`).
    ZoomIn,
    ZoomOut,
    ToggleFollow,
    /// The library sidebar / the drawer (`Ctrl+B` / `Ctrl+D`, M4-14).
    ToggleSidebar,
    ToggleDrawer,
    /// `Ctrl+T`: the trainer strip under the waveform on / off (M4-30).
    ToggleTrainerStrip,
    /// Undo / redo of the loop's A and B (`Ctrl+Z` / `Ctrl+Shift+Z`, M4-16b).
    Undo,
    Redo,
    /// `Ctrl+Enter`: the pass was clean (trainer manual gate, M4-17).
    TrainerConfirm,
    /// `Ctrl+E`: the Export tab of the drawer (M4-18).
    Export,
    Help,
    /// `F11` enters or leaves stage mode; `Esc` leaves it (M4-19).
    ToggleStage,
    LeaveStage,
}

/// What a key is bound to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Bound {
    Act(Action),
    Ui(UiAction),
}

/// One row of the table. An empty `what` keeps the row out of the help; `keys` overrides the
/// generated key text (a range such as `1-9`).
#[derive(Debug, Clone, Copy)]
pub struct Binding {
    pub key: Key,
    pub to: Bound,
    pub group: &'static str,
    pub keys: Option<&'static str>,
    pub what: &'static str,
}

const NONE: Mods = Mods::NONE;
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
const CTRL_SHIFT: Mods = Mods {
    shift: true,
    ctrl: true,
    alt: false,
};

/// The EQ & Mix rows (M4-12): `E`, `B` (SPEC-GUI-020), and the keys the spec leaves open.
fn mix_rows() -> Vec<Binding> {
    use crate::mix::MixAction as M;
    let alt = Mods {
        shift: false,
        ctrl: false,
        alt: true,
    };
    let ctrl_alt = Mods {
        shift: false,
        ctrl: true,
        alt: true,
    };
    let g = "EQ and mix";
    let mut v = Vec::new();
    let mut row = |code, mods, m, keys, what| {
        v.push(Binding {
            key: Key::new(code, mods),
            to: Bound::Act(Action::Mix(m)),
            group: g,
            keys,
            what,
        });
    };
    let c = Code::Char;
    row(
        c('b'),
        NONE,
        M::ToggleBypass,
        None,
        "process bypass on / off",
    );
    row(c('e'), NONE, M::ToggleEq, None, "EQ bypass on / off");
    row(
        c('k'),
        NONE,
        M::CycleChannelMode,
        None,
        "channel mode: next",
    );
    row(
        Code::Up,
        alt,
        M::VolumeStep(1.0),
        Some("Alt+Up / Down"),
        "volume +1 / -1 dB",
    );
    row(Code::Down, alt, M::VolumeStep(-1.0), None, "");
    row(
        Code::Left,
        alt,
        M::BalanceStep(-10.0),
        Some("Alt+Left / Right"),
        "balance -10 / +10",
    );
    row(Code::Right, alt, M::BalanceStep(10.0), None, "");
    row(
        c('u'),
        NONE,
        M::SpeedPreset(50.0),
        Some("U / I"),
        "speed 50% / 75% toggle",
    );
    row(c('i'), NONE, M::SpeedPreset(75.0), None, "");
    row(c('y'), NONE, M::PitchToggle, None, "pitch off / back on");
    row(
        c('r'),
        CTRL_SHIFT,
        M::ResetSong,
        None,
        "reset song settings",
    );
    for n in 1..=10u8 {
        let d = c((b'0' + n % 10) as char);
        let (k1, w1, k2, w2) = if n == 1 {
            (
                Some("Alt+1-9, 0"),
                "EQ preset slot 1-10",
                Some("Ctrl+Alt+1-9, 0"),
                "store the EQ in slot 1-10",
            )
        } else {
            (None, "", None, "")
        };
        row(d, alt, M::RecallPreset(n), k1, w1);
        row(d, ctrl_alt, M::StorePreset(n), k2, w2);
    }
    v
}

/// The whole table, in help order.
pub fn gui_bindings() -> Vec<Binding> {
    use Action as A;
    use Bound::{Act, Ui};
    let c = Code::Char;
    let mut v: Vec<Binding> = Vec::new();
    let mut add = |group, code, mods, to, keys, what| {
        v.push(Binding {
            key: Key::new(code, mods),
            to,
            group,
            keys,
            what,
        });
    };
    let t = "Transport";
    add(t, c(' '), NONE, Act(A::TogglePlay), None, "play / pause");
    add(t, Code::PageDown, NONE, Act(A::TogglePlay), None, "");
    add(
        t,
        Code::Enter,
        NONE,
        Act(A::PlayFromLastStart),
        None,
        "play from last start",
    );
    add(t, Code::PageUp, NONE, Act(A::PlayFromLastStart), None, "");
    add(
        t,
        Code::Enter,
        SHIFT,
        Act(A::PlayFromLoopStart),
        None,
        "play from loop A",
    );
    add(
        t,
        Code::Home,
        NONE,
        Act(A::GoStart),
        Some("Home / End"),
        "song start / end",
    );
    add(t, Code::End, NONE, Act(A::GoEnd), None, "");
    add(
        t,
        Code::Left,
        NONE,
        Act(A::Seek(-2.0)),
        Some("Left / Right"),
        "seek 2 s, or nudge 10 ms",
    );
    add(t, Code::Right, NONE, Act(A::Seek(2.0)), None, "");
    add(
        t,
        Code::Left,
        SHIFT,
        Act(A::Seek(-10.0)),
        Some("Shift+Left / Right"),
        "seek 10 s, or nudge 100 ms",
    );
    add(t, Code::Right, SHIFT, Act(A::Seek(10.0)), None, "");
    add(
        t,
        Code::Left,
        CTRL,
        Act(A::NudgeFine(-1.0)),
        Some("Ctrl+Left / Right"),
        "nudge 1 ms",
    );
    add(t, Code::Right, CTRL, Act(A::NudgeFine(1.0)), None, "");
    let l = "Loop";
    add(
        l,
        c('['),
        NONE,
        Act(A::SetA),
        Some("[ / ]"),
        "set A / B at the playhead",
    );
    add(l, c(']'), NONE, Act(A::SetB), None, "");
    add(l, c('l'), NONE, Act(A::ToggleLoop), None, "loop on / off");
    add(
        l,
        Code::Tab,
        NONE,
        Act(A::CycleSel),
        None,
        "select A, B, loop, none",
    );
    for n in 1..=9u8 {
        let (keys, what) = if n == 1 {
            (Some("1-9"), "recall saved loop")
        } else {
            (None, "")
        };
        add(
            l,
            c((b'0' + n) as char),
            NONE,
            Act(A::RecallSlot(n)),
            keys,
            what,
        );
    }
    add(l, c('0'), NONE, Act(A::ClearLoop), None, "clear loop");
    add(l, c('l'), CTRL, Act(A::SaveLoop), None, "save the loop");
    add(
        l,
        c('c'),
        NONE,
        Act(A::ToggleCount),
        None,
        "count-in on / off",
    );
    add(
        l,
        c('t'),
        NONE,
        Act(A::ToggleTrainer),
        None,
        "trainer start / stop",
    );
    let m = "Markers";
    add(m, c('m'), NONE, Act(A::AddMarker), None, "add marker");
    add(
        m,
        c(','),
        NONE,
        Act(A::PrevMarker),
        Some(", / ."),
        "previous / next marker",
    );
    add(m, c('.'), NONE, Act(A::NextMarker), None, "");
    for n in 1..=9u8 {
        let (keys, what) = if n == 1 {
            (Some("Ctrl+1-9"), "jump to marker")
        } else {
            (None, "")
        };
        add(
            m,
            c((b'0' + n) as char),
            CTRL,
            Act(A::GotoMarker(n)),
            keys,
            what,
        );
    }
    let s = "Speed and pitch";
    add(
        s,
        c('-'),
        NONE,
        Act(A::SpeedStep(-5.0)),
        Some("- / ="),
        "speed -5 / +5 points",
    );
    add(s, c('='), NONE, Act(A::SpeedStep(5.0)), None, "");
    add(
        s,
        c('-'),
        SHIFT,
        Act(A::SpeedStep(-1.0)),
        Some("Shift+- / ="),
        "speed -1 / +1 point",
    );
    add(s, c('='), SHIFT, Act(A::SpeedStep(1.0)), None, "");
    add(s, c('0'), CTRL, Act(A::SpeedReset), None, "speed 100%");
    add(
        s,
        Code::Down,
        NONE,
        Act(A::PitchStep(-100)),
        Some("Down / Up"),
        "pitch -1 / +1 semitone",
    );
    add(s, Code::Up, NONE, Act(A::PitchStep(100)), None, "");
    add(
        s,
        Code::Down,
        SHIFT,
        Act(A::PitchStep(-5)),
        Some("Shift+Down / Up"),
        "pitch -5 / +5 cents",
    );
    add(s, Code::Up, SHIFT, Act(A::PitchStep(5)), None, "");
    add(s, Code::Up, CTRL, Act(A::PitchReset), None, "reset pitch");
    let w = "Window";
    add(
        w,
        c('z'),
        NONE,
        Ui(UiAction::ZoomLoop),
        None,
        "zoom to loop",
    );
    add(
        w,
        c('z'),
        SHIFT,
        Ui(UiAction::ZoomSong),
        None,
        "zoom to song",
    );
    add(
        w,
        c('='),
        CTRL,
        Ui(UiAction::ZoomIn),
        Some("Ctrl+= / Ctrl+-"),
        "zoom in / out around the playhead",
    );
    add(w, c('-'), CTRL, Ui(UiAction::ZoomOut), None, "");
    add(
        w,
        c('f'),
        NONE,
        Ui(UiAction::ToggleFollow),
        None,
        "follow playhead on / off",
    );
    add(w, c('o'), CTRL, Ui(UiAction::Open), None, "open file");
    add(w, c('s'), CTRL, Ui(UiAction::Save), None, "save session");
    add(w, c(','), CTRL, Ui(UiAction::Settings), None, "settings");
    add(
        w,
        c('b'),
        CTRL,
        Ui(UiAction::ToggleSidebar),
        None,
        "library sidebar on / off",
    );
    add(
        w,
        c('d'),
        CTRL,
        Ui(UiAction::ToggleDrawer),
        None,
        "drawer on / off",
    );
    add(
        w,
        c('t'),
        CTRL,
        Ui(UiAction::ToggleTrainerStrip),
        None,
        "trainer strip on / off",
    );
    add(
        w,
        c('n'),
        CTRL,
        Act(A::Track(true)),
        Some("Ctrl+N / Ctrl+P"),
        "next / previous playlist track",
    );
    add(w, c('p'), CTRL, Act(A::Track(false)), None, "");
    add(w, c('z'), CTRL, Ui(UiAction::Undo), None, "undo loop edit");
    add(
        w,
        c('z'),
        Mods {
            shift: true,
            ctrl: true,
            alt: false,
        },
        Ui(UiAction::Redo),
        None,
        "redo loop edit",
    );
    add(
        w,
        Code::Enter,
        CTRL,
        Ui(UiAction::TrainerConfirm),
        None,
        "trainer: confirm a clean pass",
    );
    add(w, c('e'), CTRL, Ui(UiAction::Export), None, "export panel");
    add(w, c('?'), NONE, Ui(UiAction::Help), None, "this help");
    add(
        w,
        Code::F(11),
        NONE,
        Ui(UiAction::ToggleStage),
        None,
        "stage mode on / off",
    );
    add(
        w,
        Code::Esc,
        NONE,
        Ui(UiAction::LeaveStage),
        None,
        "leave stage mode",
    );
    v.extend(mix_rows());
    v
}

fn find(k: Key) -> Option<Bound> {
    let k = norm(k);
    gui_bindings()
        .into_iter()
        .find(|b| b.key == k)
        .map(|b| b.to)
}

/// The player action bound to `k`, if any. Shift is part of the key, except for `?`.
pub fn gui_map(k: Key) -> Option<Action> {
    match find(k)? {
        Bound::Act(a) => Some(a),
        Bound::Ui(_) => None,
    }
}

/// The window-level action bound to `k`, if any.
pub fn gui_ui(k: Key) -> Option<UiAction> {
    match find(k)? {
        Bound::Ui(u) => Some(u),
        Bound::Act(_) => None,
    }
}

fn norm(k: Key) -> Key {
    match k.code {
        Code::Char('?') => Key::plain(k.code),
        _ => k,
    }
}

pub(crate) fn key_text(k: Key) -> String {
    let name = match k.code {
        Code::Char(' ') => "Space".to_string(),
        Code::Char(c) => c.to_ascii_uppercase().to_string(),
        Code::PageUp => "PgUp".into(),
        Code::PageDown => "PgDn".into(),
        Code::F(n) => format!("F{n}"),
        other => format!("{other:?}"),
    };
    let m = k.mods;
    format!(
        "{}{}{}{name}",
        if m.ctrl { "Ctrl+" } else { "" },
        if m.alt { "Alt+" } else { "" },
        if m.shift { "Shift+" } else { "" }
    )
}

/// The help overlay: groups of (keys, what), from the same table. The pedal keys are listed
/// beside the key they repeat.
pub fn gui_help() -> Vec<(&'static str, Vec<(String, &'static str)>)> {
    let mut out: Vec<(&'static str, Vec<(String, &'static str)>)> = Vec::new();
    let all = gui_bindings();
    for b in all.iter().filter(|b| !b.what.is_empty()) {
        let mut keys = b.keys.map_or_else(|| key_text(b.key), str::to_string);
        for alt in all
            .iter()
            .filter(|o| o.what.is_empty() && o.to == b.to && o.key != b.key)
        {
            if matches!(alt.key.code, Code::PageUp | Code::PageDown) {
                keys = format!("{keys} / {}", key_text(alt.key));
            }
        }
        match out.iter_mut().find(|(g, _)| *g == b.group) {
            Some((_, rows)) => rows.push((keys, b.what)),
            None => out.push((b.group, vec![(keys, b.what)])),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(code: Code, mods: Mods) -> Key {
        Key::new(code, mods)
    }

    #[test]
    fn every_row_resolves_to_itself() {
        for b in gui_bindings() {
            match b.to {
                Bound::Act(a) => assert_eq!(gui_map(b.key), Some(a), "{:?}", b.key),
                Bound::Ui(u) => assert_eq!(gui_ui(b.key), Some(u), "{:?}", b.key),
            }
        }
    }

    #[test]
    fn no_key_is_bound_twice() {
        let all = gui_bindings();
        for (i, a) in all.iter().enumerate() {
            assert!(all[i + 1..].iter().all(|b| b.key != a.key), "{:?}", a.key);
        }
    }

    #[test]
    fn spec_rows() {
        let c = Code::Char;
        assert_eq!(gui_map(k(c('='), NONE)), Some(Action::SpeedStep(5.0)));
        assert_eq!(gui_map(k(c('-'), SHIFT)), Some(Action::SpeedStep(-1.0)));
        assert_eq!(gui_map(k(Code::Right, SHIFT)), Some(Action::Seek(10.0)));
        assert_eq!(gui_map(k(Code::PageDown, NONE)), Some(Action::TogglePlay));
        assert_eq!(
            gui_map(k(Code::PageUp, NONE)),
            Some(Action::PlayFromLastStart)
        );
        assert_eq!(gui_map(k(c('5'), NONE)), Some(Action::RecallSlot(5)));
        assert_eq!(gui_map(k(c('l'), CTRL)), Some(Action::SaveLoop));
        assert_eq!(gui_map(k(c('t'), NONE)), Some(Action::ToggleTrainer));
        assert_eq!(gui_ui(k(c('z'), SHIFT)), Some(UiAction::ZoomSong));
        assert_eq!(gui_ui(k(c(','), CTRL)), Some(UiAction::Settings));
        assert_eq!(gui_ui(k(c('t'), CTRL)), Some(UiAction::ToggleTrainerStrip));
        assert_eq!(gui_ui(k(c('?'), SHIFT)), Some(UiAction::Help));
        assert_eq!(gui_ui(k(Code::F(11), NONE)), Some(UiAction::ToggleStage));
        assert_eq!(gui_ui(k(Code::Esc, NONE)), Some(UiAction::LeaveStage));
        assert_eq!(gui_map(k(c('q'), NONE)), None);
    }

    #[test]
    fn help_lists_the_table() {
        let h = gui_help();
        let rows: Vec<_> = h.iter().flat_map(|(_, r)| r.iter()).collect();
        assert!(
            rows.iter()
                .any(|(k, w)| k == "Space / PgDn" && *w == "play / pause")
        );
        assert!(rows.iter().any(|(k, _)| k == "1-9"));
        assert!(rows.iter().any(|(k, _)| k == "Ctrl+L"));
    }
}
