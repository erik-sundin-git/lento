// SPDX-License-Identifier: GPL-3.0-or-later
//! The Export tab's options (M4-18; SPEC-GUI-014 Export). Toolkit-free state only: the
//! background runner and the render settings live in `lento-render` (`background`) and the
//! window (ADR 0006: `control` has no render or decode dependency).

use std::path::PathBuf;

/// The output formats the tab offers (the window hides MP3 unless render has the `mp3` feature).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fmt {
    Wav16,
    Wav24,
    Wav32f,
    Flac16,
    Flac24,
    Ogg,
    Opus,
    Mp3,
}

impl Fmt {
    pub const ALL: [Fmt; 8] = [
        Fmt::Wav16,
        Fmt::Wav24,
        Fmt::Wav32f,
        Fmt::Flac16,
        Fmt::Flac24,
        Fmt::Ogg,
        Fmt::Opus,
        Fmt::Mp3,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Fmt::Wav16 => "WAV 16-bit",
            Fmt::Wav24 => "WAV 24-bit",
            Fmt::Wav32f => "WAV 32-bit float",
            Fmt::Flac16 => "FLAC 16-bit",
            Fmt::Flac24 => "FLAC 24-bit",
            Fmt::Ogg => "Ogg Vorbis",
            Fmt::Opus => "Opus",
            Fmt::Mp3 => "MP3",
        }
    }
}

/// The output rates the tab offers (SPEC-EXP-003 AC4).
pub const RATES: [u32; 4] = [44_100, 48_000, 88_200, 96_000];

/// What to export (SPEC-GUI-014: song / range / loop x N).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Song,
    /// The A-B region once, as a plain range.
    Range,
    /// The loop played `passes` times, with the practice gap, count-in and pre-roll.
    Loop,
}

/// The Export tab's settings.
#[derive(Debug, Clone, PartialEq)]
pub struct Opts {
    pub fmt: Fmt,
    /// Ogg quality 0..=10 and Opus bitrate, kbit/s.
    pub ogg_quality: u8,
    pub opus_kbps: u16,
    /// MP3 VBR quality 0..=9 (lower is better).
    pub mp3_vbr: u8,
    pub scope: Scope,
    pub passes: u32,
    pub fade_in: f64,
    pub fade_out: f64,
    pub normalize: bool,
    pub normalize_dbfs: f32,
    pub template: String,
    /// Apply the playback volume to the file (SPEC-EXP-004); off by default.
    pub apply_volume: bool,
    /// Output sample rate in Hz; `None`: the song's own (SPEC-EXP-003 AC4).
    pub rate: Option<u32>,
    /// Destination folder; `None`: next to the song.
    pub dir: Option<PathBuf>,
}

impl Default for Opts {
    fn default() -> Self {
        Self {
            fmt: Fmt::Wav16,
            ogg_quality: 6,
            opus_kbps: 128,
            mp3_vbr: 2,
            scope: Scope::Song,
            passes: 1,
            fade_in: 0.0,
            fade_out: 0.0,
            normalize: false,
            normalize_dbfs: -1.0,
            template: "{stem}-{speed}.{ext}".into(),
            apply_volume: false,
            rate: None,
            dir: None,
        }
    }
}
