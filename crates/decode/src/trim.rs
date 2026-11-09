// SPDX-License-Identifier: GPL-3.0-or-later
//! Container-level trims that Symphonia does not apply itself (CLAUDE.md rule 4).
//!
//! Symphonia's gapless mode already removes the encoder delay and padding of MP3 (LAME/Xing)
//! and Ogg Vorbis, and lossless formats have none, so M1-04 needs no trim. M1-04b fills
//! [`plan`] with the MP4 edit list (`elst`/`iTunSMPB`) and the Matroska/WebM end padding.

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

/// The trim for this track. Nothing yet: every container we accept in M1-04 is trimmed by
/// Symphonia (see `support::check`).
pub(crate) fn plan(_format: &dyn FormatReader, _track: &Track) -> Trim {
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
