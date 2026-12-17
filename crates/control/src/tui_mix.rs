// SPDX-License-Identifier: GPL-3.0-or-later
//! The terminal keys for EQ, mix and the other M4-12 actions (M4-22; SPEC-CLI-012 AC2,
//! SPEC-INPUT-001 AC1). `tui_map` asks `tui_mix` for plain keys. A terminal cannot deliver the
//! GUI's `Alt+Up/Down/Left/Right` and `Alt+digit` rows in a way that is free here (Alt+digit
//! is "go to marker n"), so the effects get plain letters, and `! @ # $ % ^` pick the six
//! built-in EQ presets. `HELP` lists them in the "EQ and mix" group.

use crate::actions::Action;
use crate::actions::View;
use crate::mix::{MODES, MixAction as M, mode_label};

/// The plain-key mix bindings, as rows for the tests and the help.
pub fn tui_mix(c: char) -> Option<M> {
    Some(match c {
        'b' => M::ToggleBypass,
        'e' => M::ToggleEq,
        'k' => M::CycleChannelMode,
        'z' => M::VolumeStep(-1.0),
        'Z' => M::VolumeStep(1.0),
        'j' => M::BalanceStep(-10.0),
        'J' => M::BalanceStep(10.0),
        'u' => M::SpeedPreset(50.0),
        'i' => M::SpeedPreset(75.0),
        'y' => M::PitchToggle,
        'Y' => M::ResetSong,
        '!' => M::Preset(0),
        '@' => M::Preset(1),
        '#' => M::Preset(2),
        '$' => M::Preset(3),
        '%' => M::Preset(4),
        '^' => M::Preset(5),
        _ => return None,
    })
}

/// `tui_mix` as an `Action`.
pub fn tui_mix_action(c: char) -> Option<Action> {
    tui_mix(c).map(Action::Mix)
}

/// The one-line EQ and mix status, or `None` while everything is neutral
/// (flat EQ, stereo, centred, 0 dB, no bypass).
pub fn mix_status(v: &View) -> Option<String> {
    let e = v.eq();
    let flat = e.bands.iter().all(|b| *b == 0.0) && e.preamp_db == 0.0;
    let (mode, bal, vol) = (v.channel_mode(), v.balance(), v.volume_db());
    let bypass = v.session.playback.bypass;
    if flat && !e.bypass && !bypass && mode == MODES[0] && bal == 0.0 && vol == 0.0 {
        return None;
    }
    Some(status_text(v))
}

/// The same line, always (the full screen shows it every time).
pub fn status_text(v: &View) -> String {
    let e = v.eq();
    let flat = e.bands.iter().all(|b| *b == 0.0) && e.preamp_db == 0.0;
    let eq = match (e.bypass, flat) {
        (true, _) => tr!("mixstat-eq-off"),
        (false, true) => tr!("mixstat-eq-flat"),
        (false, false) => tr!("mixstat-eq-on"),
    };
    let mut s = format!("{eq}  {}", mode_label(v.channel_mode()));
    let bal = v.balance();
    if bal != 0.0 {
        s.push_str(&format!(
            "  {}",
            tr!("mixstat-bal", "b" => format!("{bal:+.0}"))
        ));
    }
    let vol = v.volume_db();
    if vol.is_finite() {
        s.push_str(&format!(
            "  {}",
            tr!("mixstat-vol", "db" => format!("{vol:+.1}"))
        ));
    } else {
        s.push_str(&format!("  {}", tr!("mixstat-vol-muted")));
    }
    if v.session.playback.bypass {
        s.push_str(&format!("  {}", tr!("mixstat-bypass")));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::tui_mix;
    use crate::actions::HELP;

    /// `HELP` is written by hand: every mix key must appear in one of its key columns.
    #[test]
    fn every_mix_key_is_in_help() {
        let keys: String = HELP
            .iter()
            .flat_map(|(_, rows)| rows.iter().map(|r| r.0))
            .collect();
        let bound: Vec<char> = (' '..='~').filter(|c| tui_mix(*c).is_some()).collect();
        assert!(bound.len() >= 17);
        for c in bound {
            assert!(keys.contains(c), "mix key {c:?} is not in HELP");
        }
    }
}
