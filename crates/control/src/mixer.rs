// SPDX-License-Identifier: GPL-3.0-or-later
//! The stem mixer model (SPEC-DSP-041 AC4, AC7), toolkit-free so the terminal player and the
//! window share it. The levels live in the session (`Session::stems`, so saving the mix is
//! saving the session); `Mixer` holds what the session does not: the stem names the engine has
//! loaded, the selected stem and whether the terminal's mixer keys are active. Every change
//! returns the engine commands to send. No stem count is assumed.

use lento_engine::Command;
use lento_session::{GAIN_MAX_DB, GAIN_MIN_DB, StemMix, StemPreset, apply_preset, builtin_presets};
use lento_types::StemLevel;
#[cfg(test)]
use lento_types::{Pitch, Speed};

use crate::actions::View;
use crate::mix::onoff;

/// What the mixer can do (the `Action::Stem` payload).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StemAction {
    /// Mixer keys on or off (terminal); a message only without stems.
    ToggleMode,
    /// Select the next or previous stem (wraps).
    Next,
    Prev,
    /// Gain of the selected stem, in dB steps.
    Gain(f32),
    Mute,
    Solo,
    /// Every stem back to 0 dB, unmuted, unsoloed.
    Reset,
    /// Apply preset `n` (1-based): the built-ins that fit the stems, then the user's.
    Preset(u8),
}

/// One stem as a frontend shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub name: String,
    /// `off` at the bottom of the range, else e.g. `-3 dB`.
    pub gain: String,
    pub mute: bool,
    pub solo: bool,
    pub selected: bool,
}

/// The loaded stems and the selection.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Mixer {
    names: Vec<String>,
    pub sel: usize,
    pub active: bool,
}

/// The gain as shown: the bottom of the range is silence.
pub fn gain_text(db: f32) -> String {
    if db <= GAIN_MIN_DB {
        tr!("msg-off")
    } else if db.abs() < 0.5 {
        "0 dB".into()
    } else {
        format!("{db:+.0} dB")
    }
}

impl Mixer {
    pub fn new(names: Vec<String>) -> Self {
        Self {
            names,
            sel: 0,
            active: false,
        }
    }

    pub fn names(&self) -> &[String] {
        &self.names
    }

    fn gain(&self, mix: &StemMix, i: usize) -> f32 {
        mix.get(&self.names[i]).map_or(0.0, |s| {
            if s.gain_db.is_nan() {
                0.0
            } else {
                s.gain_db.clamp(GAIN_MIN_DB, GAIN_MAX_DB)
            }
        })
    }

    /// Stem `i`'s level for the engine: the bottom of the range is `-inf`.
    pub fn level(&self, mix: &StemMix, i: usize) -> StemLevel {
        let s = mix.get(&self.names[i]);
        let g = self.gain(mix, i);
        StemLevel {
            gain_db: if g <= GAIN_MIN_DB {
                f32::NEG_INFINITY
            } else {
                g
            },
            mute: s.is_some_and(|s| s.mute),
            solo: s.is_some_and(|s| s.solo),
        }
    }

    /// All levels, in stem order (`Command::SetStemMix`).
    pub fn levels(&self, mix: &StemMix) -> Vec<StemLevel> {
        (0..self.names.len()).map(|i| self.level(mix, i)).collect()
    }

    pub fn rows(&self, mix: &StemMix) -> Vec<Row> {
        (0..self.names.len())
            .map(|i| {
                let l = self.level(mix, i);
                Row {
                    name: self.names[i].clone(),
                    gain: gain_text(self.gain(mix, i)),
                    mute: l.mute,
                    solo: l.solo,
                    selected: i == self.sel,
                }
            })
            .collect()
    }

    /// The presets that `Preset(n)` picks from: built-ins for these stems, then the user's.
    pub fn presets(&self, mix: &StemMix) -> Vec<StemPreset> {
        let names: Vec<&str> = self.names.iter().map(String::as_str).collect();
        let mut v = builtin_presets(&names);
        v.extend(mix.presets.iter().cloned());
        v
    }

    fn set_cmd(&self, mix: &StemMix, i: usize) -> Vec<Command> {
        vec![Command::SetStem {
            stem: i,
            level: self.level(mix, i),
        }]
    }

    /// Changes the mix (the session's `mix`) and returns the commands plus a message.
    pub fn apply(&mut self, mix: &mut StemMix, a: StemAction) -> (Vec<Command>, String) {
        let n = self.names.len();
        if n == 0 {
            return (vec![], tr!("msg-no-stems"));
        }
        self.sel = self.sel.min(n - 1);
        let i = self.sel;
        let name = self.names[i].clone();
        match a {
            StemAction::ToggleMode => {
                self.active = !self.active;
                (vec![], tr!("msg-stem-mixer", "s" => onoff(self.active)))
            }
            StemAction::Next | StemAction::Prev => {
                self.sel = if a == StemAction::Next {
                    (i + 1) % n
                } else {
                    (i + n - 1) % n
                };
                (vec![], tr!("msg-stem-sel", "name" => self.names[self.sel]))
            }
            StemAction::Gain(d) => {
                let g = (self.gain(mix, i) + d).clamp(GAIN_MIN_DB, GAIN_MAX_DB);
                mix.set_gain(&name, g);
                (
                    self.set_cmd(mix, i),
                    tr!("msg-stem-gain", "name" => name, "gain" => gain_text(g)),
                )
            }
            StemAction::Mute => {
                let m = !mix.get(&name).is_some_and(|s| s.mute);
                mix.set_mute(&name, m);
                let t = if m {
                    tr!("msg-stem-muted")
                } else {
                    tr!("msg-stem-unmuted")
                };
                (
                    self.set_cmd(mix, i),
                    tr!("msg-stem-gain", "name" => name, "gain" => t),
                )
            }
            StemAction::Solo => {
                let s = !mix.get(&name).is_some_and(|s| s.solo);
                mix.set_solo(&name, s);
                let t = if s {
                    tr!("msg-stem-solo")
                } else {
                    tr!("msg-stem-solo-off")
                };
                (
                    self.set_cmd(mix, i),
                    tr!("msg-stem-gain", "name" => name, "gain" => t),
                )
            }
            StemAction::Reset => {
                apply_preset(mix, &StemPreset::default());
                let c = vec![Command::SetStemMix(self.levels(mix))];
                (c, tr!("msg-stem-reset"))
            }
            StemAction::Preset(k) => {
                let p = self.presets(mix);
                match p.get(usize::from(k).wrapping_sub(1)) {
                    Some(p) => {
                        apply_preset(mix, p);
                        let c = vec![Command::SetStemMix(self.levels(mix))];
                        (c, tr!("msg-stem-preset", "name" => p.name))
                    }
                    None => (vec![], tr!("msg-no-stem-preset", "n" => k)),
                }
            }
        }
    }
}

impl View {
    /// Runs a mixer action on the loaded stems; the mix is stored in the session.
    pub fn stem_plan(&mut self, a: StemAction) -> Vec<Command> {
        let Some(m) = self.aux.stems.as_mut() else {
            self.msg = tr!("msg-no-stems-for-this-song");
            return vec![];
        };
        let (cmds, msg) = m.apply(&mut self.session.stems, a);
        self.msg = msg;
        // Mode and selection changes leave the mix alone: no session autosave for them.
        if !cmds.is_empty() {
            self.aux.dirty = true;
        }
        cmds
    }

    /// Stems of model `model` were loaded into the engine: starts the mixer and returns the
    /// commands that restore the session's mix.
    pub fn stems_loaded(&mut self, names: Vec<String>, model: &str) -> Vec<Command> {
        self.session.stems.model = Some(model.to_owned());
        let m = Mixer::new(names);
        let cmd = Command::SetStemMix(m.levels(&self.session.stems));
        self.aux.stems = Some(m);
        vec![cmd]
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn mixer(names: &[&str]) -> (Mixer, StemMix) {
        let v = names.iter().map(|s| s.to_string()).collect();
        (Mixer::new(v), StemMix::default())
    }

    fn levels(c: &[Command]) -> Vec<StemLevel> {
        match c {
            [Command::SetStemMix(l)] => l.clone(),
            c => panic!("{c:?}"),
        }
    }

    #[test]
    fn selection_wraps_for_3_and_5_stems() {
        for n in [3, 5] {
            let names: Vec<String> = (0..n).map(|i| format!("s{i}")).collect();
            let refs: Vec<&str> = names.iter().map(String::as_str).collect();
            let (mut m, mut mix) = mixer(&refs);
            m.apply(&mut mix, StemAction::Prev);
            assert_eq!(m.sel, n - 1);
            m.apply(&mut mix, StemAction::Next);
            assert_eq!(m.sel, 0);
            assert_eq!(m.levels(&mix).len(), n);
        }
    }

    #[test]
    fn gain_steps_clamp_and_bottom_is_off() {
        let (mut m, mut mix) = mixer(&["a", "b", "c"]);
        m.apply(&mut mix, StemAction::Next);
        let (c, _) = m.apply(&mut mix, StemAction::Gain(-1.0));
        assert_eq!(
            c,
            vec![Command::SetStem {
                stem: 1,
                level: StemLevel {
                    gain_db: -1.0,
                    ..Default::default()
                }
            }]
        );
        for _ in 0..10 {
            m.apply(&mut mix, StemAction::Gain(1.0));
        }
        assert_eq!(m.rows(&mix)[1].gain, "+6 dB");
        for _ in 0..100 {
            m.apply(&mut mix, StemAction::Gain(-1.0));
        }
        assert_eq!(m.rows(&mix)[1].gain, "off");
        assert_eq!(m.level(&mix, 1).gain_db, f32::NEG_INFINITY);
        assert_eq!(mix.get("b").unwrap().gain_db, -60.0);
        assert_eq!(gain_text(0.0), "0 dB");
    }

    #[test]
    fn mute_solo_toggle_and_reset() {
        let (mut m, mut mix) = mixer(&["a", "b", "c", "d", "e"]);
        m.apply(&mut mix, StemAction::Mute);
        m.apply(&mut mix, StemAction::Next);
        let (c, _) = m.apply(&mut mix, StemAction::Solo);
        assert!(matches!(&c[..], [Command::SetStem { stem: 1, level }] if level.solo));
        let r = m.rows(&mix);
        assert!(r[0].mute && r[1].solo && r[1].selected);
        m.apply(&mut mix, StemAction::Mute);
        let (c, _) = m.apply(&mut mix, StemAction::Reset);
        assert!(levels(&c).iter().all(|l| *l == StemLevel::default()));
        assert_eq!(levels(&c).len(), 5);
    }

    #[test]
    fn presets_come_from_the_session_crate_and_fit_the_stems() {
        let (mut m, mut mix) = mixer(&["vocals", "drums", "bass", "other"]);
        let names: Vec<String> = m.presets(&mix).iter().map(|p| p.name.clone()).collect();
        assert_eq!(names, ["no bass", "bass only", "no drums", "drums + bass"]);
        let (c, _) = m.apply(&mut mix, StemAction::Preset(1));
        assert!(levels(&c)[2].mute);
        let (c, _) = m.apply(&mut mix, StemAction::Preset(2));
        let l = levels(&c);
        assert!(l[2].solo && !l[2].mute);
        let (c, msg) = m.apply(&mut mix, StemAction::Preset(9));
        assert!(c.is_empty() && msg.contains("no stem preset"));
        let (m3, mix3) = mixer(&["a", "b", "c"]);
        assert!(m3.presets(&mix3).is_empty());
    }

    #[test]
    fn view_stores_the_mix_in_the_session_and_restores_it() {
        let mut v = crate::session::new_view(Default::default(), Speed::NORMAL, Pitch::ZERO);
        assert!(v.stem_plan(StemAction::Mute).is_empty());
        assert!(v.msg.contains("no stems"));
        v.stems_loaded(vec!["a".into(), "b".into(), "c".into()], "fake-3");
        v.stem_plan(StemAction::Next);
        v.stem_plan(StemAction::Gain(-3.0));
        v.stem_plan(StemAction::Mute);
        let s = v.session.stems.clone();
        assert_eq!(s.model.as_deref(), Some("fake-3"));
        assert_eq!(s.get("b").map(|b| (b.gain_db, b.mute)), Some((-3.0, true)));
        let mut w = crate::session::new_view(Default::default(), Speed::NORMAL, Pitch::ZERO);
        w.session.stems = s;
        let c = w.stems_loaded(vec!["a".into(), "b".into(), "c".into()], "fake-3");
        let l = levels(&c);
        assert_eq!((l[1].gain_db, l[1].mute), (-3.0, true));
    }
}
