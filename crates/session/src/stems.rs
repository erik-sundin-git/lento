// SPDX-License-Identifier: GPL-3.0-or-later
//! Per-song stem mix and named mix presets (SPEC-DSP-041 AC4, AC7). Pure data and pure
//! operations, no I/O. Stems are keyed by name (a string), never a fixed set: any model's
//! stem names work.

use serde::{Deserialize, Serialize};

use crate::model::Extra;

/// Lowest stored stem gain (dB). Silence is stored as `mute`.
pub const GAIN_MIN_DB: f32 = -60.0;
/// Highest stem gain (dB).
pub const GAIN_MAX_DB: f32 = 6.0;

/// One stem's mix settings. A gain of `-inf` is stored as `mute` with the gain left alone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StemSetting {
    pub name: String,
    pub gain_db: f32,
    pub mute: bool,
    pub solo: bool,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for StemSetting {
    fn default() -> Self {
        StemSetting {
            name: String::new(),
            gain_db: 0.0,
            mute: false,
            solo: false,
            extra: Extra::new(),
        }
    }
}

impl StemSetting {
    /// A neutral stem: 0 dB, not muted, not soloed.
    pub fn neutral(name: &str) -> Self {
        StemSetting {
            name: name.into(),
            ..Default::default()
        }
    }

    fn muted(name: &str) -> Self {
        StemSetting {
            mute: true,
            ..Self::neutral(name)
        }
    }

    fn soloed(name: &str) -> Self {
        StemSetting {
            solo: true,
            ..Self::neutral(name)
        }
    }
}

/// A named set of stem settings.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StemPreset {
    pub name: String,
    /// Only the stems the preset names; the others are neutral when it is applied.
    pub stems: Vec<StemSetting>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// The song's stem mix, saved in the session.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StemMix {
    /// Id of the model whose stems these are (None until a split was made).
    pub model: Option<String>,
    pub stems: Vec<StemSetting>,
    /// User presets (the built-ins come from [`builtin_presets`] and are not stored).
    pub presets: Vec<StemPreset>,
    #[serde(flatten)]
    pub extra: Extra,
}

/// One stem's clamped values for the engine (see `Session::restore`).
#[derive(Debug, Clone, PartialEq)]
pub struct RestoredStem {
    pub name: String,
    pub gain_db: f32,
    pub mute: bool,
    pub solo: bool,
}

fn clamp_gain(g: f32) -> f32 {
    if g.is_nan() {
        0.0
    } else {
        g.clamp(GAIN_MIN_DB, GAIN_MAX_DB)
    }
}

impl StemMix {
    /// The setting for `name`, if any.
    pub fn get(&self, name: &str) -> Option<&StemSetting> {
        self.stems.iter().find(|s| s.name == name)
    }

    fn entry(&mut self, name: &str) -> &mut StemSetting {
        let i = match self.stems.iter().position(|s| s.name == name) {
            Some(i) => i,
            None => {
                self.stems.push(StemSetting::neutral(name));
                self.stems.len() - 1
            }
        };
        &mut self.stems[i]
    }

    /// Set a stem's gain. `-inf` mutes the stem and keeps its previous gain; other values
    /// clamp to [`GAIN_MIN_DB`, `GAIN_MAX_DB`].
    pub fn set_gain(&mut self, name: &str, db: f32) {
        let e = self.entry(name);
        if db == f32::NEG_INFINITY {
            e.mute = true;
        } else {
            e.gain_db = clamp_gain(db);
        }
    }

    pub fn set_mute(&mut self, name: &str, mute: bool) {
        self.entry(name).mute = mute;
    }

    pub fn set_solo(&mut self, name: &str, solo: bool) {
        self.entry(name).solo = solo;
    }

    /// Whether any stem *of the current model* is soloed. A solo flag on a name not in
    /// `model_stems` is kept in the file but ignored here, so a stale solo from another
    /// model never silences everything.
    pub fn any_solo(&self, model_stems: &[&str]) -> bool {
        self.stems
            .iter()
            .any(|s| s.solo && model_stems.contains(&s.name.as_str()))
    }

    /// Stored values clamped for use; names are kept as stored, including names that the
    /// current model does not have (the engine ignores those).
    pub(crate) fn restored(&self, warnings: &mut Vec<String>) -> Vec<RestoredStem> {
        self.stems
            .iter()
            .map(|s| {
                let g = clamp_gain(s.gain_db);
                if g != s.gain_db {
                    warnings.push(format!(
                        "stem {} gain {} dB is out of range; using {g} dB",
                        s.name, s.gain_db
                    ));
                }
                RestoredStem {
                    name: s.name.clone(),
                    gain_db: g,
                    mute: s.mute,
                    solo: s.solo,
                }
            })
            .collect()
    }
}

/// Save the current mix as preset `name` (replacing a preset of the same name).
/// Returns false for an empty name.
pub fn save_preset(mix: &mut StemMix, name: &str) -> bool {
    let name = name.trim();
    if name.is_empty() {
        return false;
    }
    let stems = mix.stems.clone();
    match mix.presets.iter_mut().find(|q| q.name == name) {
        Some(q) => q.stems = stems,
        None => mix.presets.push(StemPreset {
            name: name.into(),
            stems,
            extra: Extra::new(),
        }),
    }
    true
}

/// Apply `preset` to the mix. Stems it does not name become neutral (0 dB, unmuted, not
/// soloed); stems it names that the mix lacks are added.
pub fn apply_preset(mix: &mut StemMix, preset: &StemPreset) {
    for s in &mut mix.stems {
        s.gain_db = 0.0;
        s.mute = false;
        s.solo = false;
    }
    for p in &preset.stems {
        let e = mix.entry(&p.name);
        e.gain_db = clamp_gain(p.gain_db);
        e.mute = p.mute;
        e.solo = p.solo;
    }
}

/// Delete the user preset `name`; false if there was none.
pub fn delete_preset(mix: &mut StemMix, name: &str) -> bool {
    let n = mix.presets.len();
    mix.presets.retain(|p| p.name != name);
    mix.presets.len() != n
}

/// The built-in presets (by stem role name) whose stems all exist in `stem_names`.
pub fn builtin_presets(stem_names: &[&str]) -> Vec<StemPreset> {
    let has = |n: &str| stem_names.contains(&n);
    let mk = |name: &str, stems: Vec<StemSetting>| StemPreset {
        name: name.into(),
        stems,
        extra: Extra::new(),
    };
    let mut v = vec![];
    if has("bass") {
        v.push(mk("no bass", vec![StemSetting::muted("bass")]));
        v.push(mk("bass only", vec![StemSetting::soloed("bass")]));
    }
    if has("drums") {
        v.push(mk("no drums", vec![StemSetting::muted("drums")]));
    }
    if has("drums") && has("bass") {
        v.push(mk(
            "drums + bass",
            vec![StemSetting::soloed("drums"), StemSetting::soloed("bass")],
        ));
    }
    v
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::Session;

    #[test]
    fn old_session_without_stems_loads_neutral() {
        let s: Session = serde_json::from_str(r#"{"format":"lento-session","version":1}"#).unwrap();
        assert_eq!(s.stems, StemMix::default());
    }

    #[test]
    fn mix_round_trips_with_unknown_fields_and_odd_names() {
        let j = r#"{"stems":{"model":"m1","future":7,"stems":[
            {"name":"piano","gain_db":-3.5,"solo":true,"x":1},{"name":"strings"},{"name":"fx2","mute":true}],
            "presets":[{"name":"p","stems":[{"name":"piano","mute":true}],"y":2}]}}"#;
        let s: Session = serde_json::from_str(j).unwrap();
        assert_eq!(s.stems.model.as_deref(), Some("m1"));
        assert_eq!(s.stems.stems.len(), 3);
        let back: Session = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        assert_eq!(back.stems.extra["future"], 7);
        assert_eq!(back.stems.stems[0].extra["x"], 1);
        assert_eq!(back.stems.presets[0].extra["y"], 2);
    }

    #[test]
    fn neg_inf_gain_becomes_mute_and_gain_clamps() {
        let mut m = StemMix::default();
        m.set_gain("a", f32::NEG_INFINITY);
        assert!(m.get("a").unwrap().mute);
        assert_eq!(m.get("a").unwrap().gain_db, 0.0);
        m.set_gain("b", 40.0);
        m.set_gain("c", -200.0);
        assert_eq!(m.get("b").unwrap().gain_db, GAIN_MAX_DB);
        assert_eq!(m.get("c").unwrap().gain_db, GAIN_MIN_DB);
    }

    #[test]
    fn restore_clamps_gain_and_keeps_unknown_solo() {
        let mut s = Session::default();
        s.stems.stems = vec![
            StemSetting {
                name: "guitar".into(),
                gain_db: 20.0,
                ..Default::default()
            },
            StemSetting {
                name: "gone".into(),
                gain_db: -90.0,
                solo: true,
                ..Default::default()
            },
        ];
        let r = s.restore(100.0);
        assert_eq!(r.stems[0].gain_db, GAIN_MAX_DB);
        assert_eq!(r.stems[1].gain_db, GAIN_MIN_DB);
        assert!(r.stems[1].solo);
        assert_eq!(r.warnings.len(), 2);
        assert!(!s.stems.any_solo(&["guitar", "keys", "voice"]));
        assert!(s.stems.any_solo(&["gone"]));
    }

    #[test]
    fn preset_save_apply_delete() {
        let mut m = StemMix::default();
        m.set_gain("a", -6.0);
        m.set_solo("b", true);
        assert!(save_preset(&mut m, "mine"));
        assert!(!save_preset(&mut m, "  "));
        m.set_gain("a", 0.0);
        m.set_solo("b", false);
        m.set_mute("c", true);
        let p = m.presets[0].clone();
        apply_preset(&mut m, &p);
        assert_eq!(m.get("a").unwrap().gain_db, -6.0);
        assert!(m.get("b").unwrap().solo);
        assert_eq!(m.get("c").unwrap(), &StemSetting::neutral("c"));
        save_preset(&mut m, "mine");
        assert_eq!(m.presets.len(), 1);
        assert!(delete_preset(&mut m, "mine"));
        assert!(!delete_preset(&mut m, "mine"));
    }

    #[test]
    fn apply_preset_leaves_unnamed_stems_neutral_and_adds_missing() {
        let mut m = StemMix::default();
        m.set_gain("x", 3.0);
        m.set_solo("y", true);
        let p = StemPreset {
            name: "p".into(),
            stems: vec![StemSetting::muted("z")],
            ..Default::default()
        };
        apply_preset(&mut m, &p);
        assert_eq!(m.get("x").unwrap(), &StemSetting::neutral("x"));
        assert_eq!(m.get("y").unwrap(), &StemSetting::neutral("y"));
        assert!(m.get("z").unwrap().mute);
    }

    /// M7-03 AC3: nested stem names (ADR 0011) round-trip in the mix and in presets.
    #[test]
    fn nested_stem_names_round_trip_in_mix_and_presets() {
        let mut s = Session::default();
        s.stems.set_gain("vocals", -3.0);
        s.stems.set_mute("vocals/backing", true);
        s.stems.set_solo("vocals/lead", true);
        assert!(save_preset(&mut s.stems, "lead only"));
        let back: Session = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back, s);
        let p = back.stems.presets[0].clone();
        let names: Vec<&str> = p.stems.iter().map(|x| x.name.as_str()).collect();
        assert_eq!(names, ["vocals", "vocals/backing", "vocals/lead"]);
        let mut m = StemMix::default();
        apply_preset(&mut m, &p);
        assert!(m.get("vocals/lead").unwrap().solo);
        assert!(m.get("vocals/backing").unwrap().mute);
        assert!(m.any_solo(&["vocals", "vocals/lead", "vocals/backing"]));
        let r = back.restore(100.0);
        assert!(r.stems.iter().any(|x| x.name == "vocals/lead" && x.solo));
        assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    }

    #[test]
    fn builtins_need_their_stem_names() {
        let names = |v: Vec<StemPreset>| v.into_iter().map(|p| p.name).collect::<Vec<_>>();
        assert!(builtin_presets(&["a", "b", "c"]).is_empty());
        assert_eq!(names(builtin_presets(&["drums", "x", "y"])), ["no drums"]);
        assert_eq!(
            names(builtin_presets(&["bass", "drums", "g", "k", "v"])),
            ["no bass", "bass only", "no drums", "drums + bass"]
        );
        let p = &builtin_presets(&["bass", "drums"])[3];
        assert!(p.stems.iter().all(|s| s.solo));
    }
}
