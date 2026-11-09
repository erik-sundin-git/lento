// SPDX-License-Identifier: GPL-3.0-or-later
//! Container-level trims that Symphonia does not apply itself (CLAUDE.md rule 4).
//!
//! Symphonia's gapless mode already removes the encoder delay and padding of MP3 (LAME/Xing)
//! and Ogg Vorbis, and lossless formats have none. M1-04 adds the decoder delay of MP3
//! without a tag. M1-04b fills [`plan`] with the MP4 edit list (`elst`/`iTunSMPB`) and the
//! Matroska/WebM end padding.

use symphonia::core::codecs::audio::well_known::CODEC_ID_MP3;
use symphonia::core::formats::{FormatReader, Track};

/// Frames to drop at the start and the number of frames to keep after that.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Trim {
    /// Leading frames to drop.
    pub(crate) start: u64,
    /// Frames to keep after `start` (`None` = all).
    pub(crate) keep: Option<u64>,
}

impl Trim {
    /// Of a decoded packet covering frames `at..at + len` (before trimming), the part to keep,
    /// as a range of frames within the packet.
    pub(crate) fn window(&self, at: u64, len: u64) -> (u64, u64) {
        let from = self.start.saturating_sub(at).min(len);
        let end = match self.keep {
            Some(k) => (self.start + k).saturating_sub(at).min(len),
            None => len,
        };
        (from, end.max(from))
    }
}

/// MP3 decoder delay (528 + 1 frames), present in every MP3 stream.
pub(crate) const MP3_DECODER_DELAY: u64 = 529;

/// The trim for this track. Only MP3 without a LAME/Xing tag needs one in M1-04: Symphonia
/// then knows no delay and trims nothing, so we remove the standard decoder delay, as
/// ffmpeg does. (The encoder's own delay is unknowable without the tag.)
pub(crate) fn plan(_format: &dyn FormatReader, track: &Track) -> Trim {
    let codec = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .map(|a| a.codec);
    if codec == Some(CODEC_ID_MP3) && track.delay.is_none() {
        return Trim {
            start: MP3_DECODER_DELAY,
            keep: None,
        };
    }
    Trim::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_cuts_start_and_end() {
        let t = Trim {
            start: 1024,
            keep: Some(2000),
        };
        assert_eq!(t.window(0, 1024), (1024, 1024));
        assert_eq!(t.window(1024, 1024), (0, 1024));
        assert_eq!(t.window(2048, 1024), (0, 976));
        assert_eq!(t.window(4096, 1024), (0, 0));
        assert_eq!(Trim::default().window(0, 10), (0, 10));
    }
}
