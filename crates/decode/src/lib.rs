// SPDX-License-Identifier: GPL-3.0-or-later
//! Audio file decoding to interleaved f32 in RAM (ADR 0002).
//!
//! [`open`] probes a file, reads its [`SongInfo`] (SPEC-PLAY-003) and refuses what we cannot
//! decode correctly. [`Source::decode`] then decodes the whole file into a [`Pcm`], or
//! [`Source::spawn`] does it on a background thread while the decoded prefix is already
//! readable (SPEC-PLAY-001 AC3). Encoder delay and padding are removed (SPEC-PLAY-002, CLAUDE.md
//! rule 4), so frame 0 is the first real sample and seeking is plain indexing ([`Cursor`]).
//!
//! Supported: WAV, AIFF, FLAC, ALAC, MP3 (LAME/Xing gapless), Vorbis and Opus in Ogg or
//! Matroska/WebM, and AAC-LC (MP4/M4A with its edit list or `iTunSMPB`, and raw ADTS). The
//! trims Symphonia does not apply are in `trim.rs`. HE-AAC is refused with its own error.

mod mkv;
mod mp4;
mod pcm;
mod source;
mod support;
mod trim;

use std::path::{Path, PathBuf};

pub use pcm::{CHUNK_FRAMES, Cursor, Pcm, ReadStatus, StopReason, WaitStatus};
pub use source::{DecodeJob, Progress, Source, open};

/// Songs shorter than this are rejected (SPEC-PLAY-001 AC5).
pub const MIN_DURATION_SECS: f64 = 0.25;

/// What we know about a song after probing (SPEC-PLAY-003).
#[derive(Clone, Debug, PartialEq)]
pub struct SongInfo {
    /// The file.
    pub path: PathBuf,
    /// Container short name, e.g. `wave`, `mp3`, `ogg`.
    pub container: String,
    /// Codec short name, e.g. `pcm_s16le`, `flac`, `mp3`, `vorbis`.
    pub codec: String,
    /// Sample rate in Hz.
    pub sample_rate: u32,
    /// Channels in the file.
    pub channels: u16,
    /// Length after trimming as the container reports it; the decoded [`Pcm`] is exact.
    pub frames: Option<u64>,
    /// Title tag.
    pub title: Option<String>,
    /// Artist tag.
    pub artist: Option<String>,
    /// Album tag.
    pub album: Option<String>,
}

impl SongInfo {
    /// Duration in seconds, if the container reports the length.
    pub fn duration_secs(&self) -> Option<f64> {
        self.frames.map(|f| f as f64 / self.sample_rate as f64)
    }

    /// The title tag, or the file name without tags (window title / TUI header).
    pub fn display_title(&self) -> String {
        match &self.title {
            Some(t) => t.clone(),
            None => self.path.file_name().map_or_else(
                || self.path.display().to_string(),
                |n| n.to_string_lossy().into_owned(),
            ),
        }
    }
}

/// A decode failure, naming the file and the reason (SPEC-PLAY-001 AC4).
#[derive(Debug, thiserror::Error)]
#[error("{}: {kind}", path.display())]
pub struct DecodeError {
    /// The file.
    pub path: PathBuf,
    /// Why it failed.
    pub kind: ErrorKind,
}

impl DecodeError {
    pub(crate) fn new(path: &Path, kind: ErrorKind) -> Self {
        Self {
            path: path.to_path_buf(),
            kind,
        }
    }
}

/// Why decoding failed.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ErrorKind {
    /// The file could not be read.
    #[error("cannot read file: {0}")]
    Io(#[from] std::io::Error),
    /// Not a container format we recognise.
    #[error("unsupported or unrecognised file format")]
    UnknownFormat,
    /// The file has no audio track.
    #[error("no audio track")]
    NoAudioTrack,
    /// A codec we cannot decode.
    #[error("unsupported codec: {0}")]
    UnsupportedCodec(String),
    /// Recognised, but not decoded correctly yet (encoder delay or padding would remain).
    #[error("{0} is not supported yet")]
    NotYetSupported(&'static str),
    /// HE-AAC (SBR/PS): the pure-Rust decoder would silently play only the half-rate core.
    #[error("HE-AAC is not supported without the FFmpeg build feature")]
    HeAac,
    /// The data is damaged.
    #[error("corrupt or truncated audio: {0}")]
    Corrupt(String),
    /// Shorter than [`MIN_DURATION_SECS`].
    #[error("too short ({secs:.3} s, the minimum is 0.25 s)")]
    TooShort {
        /// The length found.
        secs: f64,
    },
    /// The decode was cancelled.
    #[error("decoding cancelled")]
    Cancelled,
    /// A bug: a panic in the decoder or the progress callback, or no decode thread.
    #[error("internal error: {0}")]
    Internal(&'static str),
}
