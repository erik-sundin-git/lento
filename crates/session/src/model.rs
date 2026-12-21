// SPDX-License-Identifier: GPL-3.0-or-later
//! Session data model (SPEC-SESS-010). Program-wide settings are not stored here (SPEC-SESS-011).

use crate::{CURRENT_VERSION, FORMAT};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Unknown fields, preserved verbatim.
pub type Extra = Map<String, Value>;

macro_rules! sect {
    ($(#[$m:meta])* [$($d:ident),*] $name:ident { $($(#[$fm:meta])* $f:ident : $t:ty),* $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, PartialEq, Serialize, Deserialize $(, $d)*)]
        #[serde(default)]
        pub struct $name {
            $($(#[$fm])* pub $f: $t,)*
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
               stretch_quality: Option<String>, bypass: bool,
               balance: f64, channel_mode: ChannelMode, rewind_on_stop_s: f64,
               formant: bool });
sect!(/// Equalizer band.
    [Default] EqBand { r#type: String, freq: f64, gain_db: f64, q: f64 });
sect!(/// Equalizer state.
    [Default] Eq { bypass: bool, preamp_db: f64, bands: Vec<EqBand> });
sect!(/// A loop region (A/B in seconds); also used for the temporary loop.
    [Default] Loop { id: String, name: String, slot: Option<u8>, a: f64, b: f64, pre_roll_s: f64,
           speed_override: Option<f64>, enabled: bool, beat_timed: bool,
           pitch_semitones: Option<i32>, cents: Option<i32>, eq: Option<Eq>,
           trainer: Option<Trainer>, trainer_reached: Option<f64>, personal_best: Option<f64> });
sect!(/// A marker.
    [Default] Marker { id: String, t: f64, label: String, color: Option<String> });
sect!(/// Tempo grid and snap setting.
    [] TempoGrid { bpm: f64, downbeat_s: f64, beats_per_bar: u32, snap: bool,
               snap_unit: Option<String>,
               /// `"auto"` for an analysed grid (M7-07); absent for a user grid, so v1 files
               /// save unchanged.
               #[serde(skip_serializing_if = "Option::is_none")] source: Option<String> });
sect!(/// Pre-roll, gap and count-in settings. `gap_s` is always the gap in seconds. A gap set in
    /// beats also has `gap_unit` = "beats" and the count in `gap_beats`; without them (old files)
    /// the gap is in seconds.
    [Default] Practice { pre_roll_s: f64, gap_s: f64, count_in_beats: u32, every_pass: bool,
               gap_unit: Option<String>, gap_beats: Option<f64> });

impl Practice {
    /// The gap's beat count when it was set in beats, else `None` (seconds).
    pub fn gap_in_beats(&self) -> Option<f64> {
        (self.gap_unit.as_deref() == Some("beats"))
            .then_some(self.gap_beats)
            .flatten()
            .filter(|b| b.is_finite() && *b >= 0.0)
    }

    /// Stores a gap in seconds (`beats` = None) or in beats (with the seconds at that beat).
    pub fn set_gap(&mut self, secs: f64, beats: Option<f64>) {
        self.gap_s = secs;
        (self.gap_unit, self.gap_beats) = match beats {
            Some(b) => (Some("beats".into()), Some(b)),
            None => (None, None),
        };
    }
}
sect!(/// Speed trainer settings.
    [Default] Trainer { enabled: bool, start_speed: f64, end_speed: f64, step: f64, repeats: u32 });

/// Channel mode (SPEC-PLAY-052), stored as a lowercase name. Mirrors the engine's mode so that
/// `session` does not depend on `dsp`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChannelMode {
    #[default]
    Stereo,
    Left,
    Right,
    Mono,
    Swap,
    Invert,
}

impl Default for Playback {
    fn default() -> Self {
        Playback {
            speed: 1.0,
            pitch_semitones: 0,
            cents: 0,
            volume: 1.0,
            stretch_quality: None,
            bypass: false,
            balance: 0.0,
            channel_mode: ChannelMode::Stereo,
            rewind_on_stop_s: 0.0,
            formant: true,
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
            source: None,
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
    /// "Loop owns settings" (SPEC-LOOP-020 AC4): recalling a loop restores its pitch and EQ.
    pub loop_owns_settings: bool,
    /// Playlist (SPEC-SESS-025): paths, order, per-track key, auto-advance and loop settings.
    pub playlist: crate::Playlist,
    /// Per-song stem mix and presets (SPEC-DSP-041 AC4, AC7).
    pub stems: crate::StemMix,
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
            loop_owns_settings: false,
            playlist: crate::Playlist::default(),
            stems: crate::StemMix::default(),
            updated: None,
            extra: Extra::new(),
        }
    }
}
