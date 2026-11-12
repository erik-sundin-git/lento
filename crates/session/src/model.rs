// SPDX-License-Identifier: GPL-3.0-or-later
//! Session data model (SPEC-SESS-010). Program-wide settings are not stored here (SPEC-SESS-011).

use crate::{CURRENT_VERSION, FORMAT};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Unknown fields, preserved verbatim.
pub type Extra = Map<String, Value>;

macro_rules! sect {
    ($(#[$m:meta])* [$($d:ident),*] $name:ident { $($f:ident : $t:ty),* $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize $(, $d)*)]
        #[serde(default)]
        pub struct $name {
            $(pub $f: $t,)*
            #[serde(flatten)]
            pub extra: Extra,
        }
    };
}

sect!(/// Song identity.
    [Default] Identity { fast_id: Option<String>, content_hash: Option<String>, size: Option<u64> });
sect!(/// Last known media facts.
    [Default] Media { last_path: Option<String>, title: Option<String>, duration_s: Option<f64>, sample_rate: Option<u32> });
sect!(/// Playback settings.
    [] Playback { speed: f64, pitch_semitones: i32, cents: i32, volume: f64,
               stretch_quality: Option<String>, bypass: bool });
sect!(/// Equalizer band.
    [Default] EqBand { r#type: String, freq: f64, gain_db: f64, q: f64 });
sect!(/// Equalizer state.
    [Default] Eq { bypass: bool, preamp_db: f64, bands: Vec<EqBand> });
sect!(/// A loop region (A/B in seconds); also used for the temporary loop.
    [Default] Loop { id: String, name: String, slot: Option<u8>, a: f64, b: f64, pre_roll_s: f64,
           speed_override: Option<f64>, enabled: bool, beat_timed: bool });
sect!(/// A marker.
    [Default] Marker { id: String, t: f64, label: String, color: Option<String> });
sect!(/// Tempo grid and snap setting.
    [] TempoGrid { bpm: f64, downbeat_s: f64, beats_per_bar: u32, snap: bool,
               snap_unit: Option<String> });
sect!(/// Pre-roll, gap and count-in settings.
    [Default] Practice { pre_roll_s: f64, gap_s: f64, count_in_beats: u32, every_pass: bool });
sect!(/// Speed trainer settings.
    [Default] Trainer { enabled: bool, start_speed: f64, end_speed: f64, step: f64, repeats: u32 });

impl Default for Playback {
    fn default() -> Self {
        Playback {
            speed: 1.0,
            pitch_semitones: 0,
            cents: 0,
            volume: 1.0,
            stretch_quality: None,
            bypass: false,
            extra: Extra::new(),
        }
    }
}

impl Default for TempoGrid {
    fn default() -> Self {
        TempoGrid {
            bpm: 120.0,
            downbeat_s: 0.0,
            beats_per_bar: 4,
            snap: false,
            snap_unit: None,
            extra: Extra::new(),
        }
    }
}

/// One song's session.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub format: String,
    pub version: u32,
    pub id: Identity,
    pub media: Media,
    pub playback: Playback,
    pub eq: Eq,
    pub temp_loop: Option<Loop>,
    pub loops: Vec<Loop>,
    pub active_loop: Option<String>,
    pub markers: Vec<Marker>,
    pub tempo: Option<TempoGrid>,
    pub practice: Practice,
    pub trainer: Trainer,
    pub position_s: f64,
    pub start_point_s: f64,
    pub notes: String,
    /// RFC 3339 time of the last update.
    pub updated: Option<String>,
    #[serde(flatten)]
    pub extra: Extra,
}

impl Default for Session {
    fn default() -> Self {
        Session {
            format: FORMAT.into(),
            version: CURRENT_VERSION,
            id: Identity::default(),
            media: Media::default(),
            playback: Playback::default(),
            eq: Eq::default(),
            temp_loop: None,
            loops: vec![],
            active_loop: None,
            markers: vec![],
            tempo: None,
            practice: Practice::default(),
            trainer: Trainer::default(),
            position_s: 0.0,
            start_point_s: 0.0,
            notes: String::new(),
            updated: None,
            extra: Extra::new(),
        }
    }
}
