// SPDX-License-Identifier: GPL-3.0-or-later
//! Container-level trims that Symphonia does not apply itself (CLAUDE.md rule 4).
//!
//! Symphonia's gapless mode already removes the encoder delay and padding of MP3 (LAME/Xing)
//! and Ogg Vorbis, the libopus adapter that of Ogg Opus, and lossless formats have none. We add
//! the decoder delay of MP3 without a tag, the AAC priming (MP4 edit list, `iTunSMPB`) and
//! the Matroska/WebM end padding.

use symphonia::core::codecs::audio::AudioCodecParameters;
use symphonia::core::codecs::audio::well_known::{CODEC_ID_AAC, CODEC_ID_MP3, CODEC_ID_OPUS};
use symphonia::core::formats::Track;

use crate::mp4::Mp4Timing;

/// Frames to drop at the start and the number of frames to keep after that.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Trim {
    /// Leading frames to drop.
    pub(crate) start: u64,
    /// Frames to keep after `start` (`None` = all).
    pub(crate) keep: Option<u64>,
    /// Frames to drop from the end of the stream (Matroska `DiscardPadding`).
    pub(crate) end: u64,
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

/// AAC priming when the container does not say: the 1024-frame encoder delay of FFmpeg's and
/// most other encoders. (Apple's 2112 always comes with an `iTunSMPB` tag.)
pub(crate) const AAC_PRIMING: u64 = 1024;

/// The trim for this track.
/// - MP3 without a LAME/Xing tag: Symphonia knows no delay and trims nothing, so we remove the
///   standard decoder delay, as ffmpeg does. (The encoder's delay is unknowable without it.)
/// - AAC: Symphonia ignores the MP4 edit list and `iTunSMPB`, so we apply them (`mp4`, read
///   from the file; `None` for raw ADTS, which has no metadata).
/// - Matroska/WebM: Symphonia drops the last block's `DiscardPadding` (`mkv_padding_ns`).
pub(crate) fn plan(
    track: &Track,
    params: &AudioCodecParameters,
    mp4: Option<&Mp4Timing>,
    mkv_padding_ns: Option<i64>,
) -> Trim {
    let rate = params.sample_rate.unwrap_or(0);
    if let Some(ns) = mkv_padding_ns.filter(|&ns| ns > 0) {
        let end = (i128::from(ns) * i128::from(rate) + 500_000_000) / 1_000_000_000;
        return Trim {
            end: end as u64,
            ..Trim::default()
        };
    }
    if params.codec == CODEC_ID_MP3 && track.delay.is_none() {
        return Trim {
            start: MP3_DECODER_DELAY,
            ..Trim::default()
        };
    }
    if params.codec == CODEC_ID_AAC {
        return aac(mp4, rate);
    }
    Trim::default()
}

/// The MP4 edit list first, as FFmpeg does, then `iTunSMPB`, then the standard priming.
/// An edit starting at 0 records no priming, so it is no better than none.
fn aac(mp4: Option<&Mp4Timing>, rate: u32) -> Trim {
    // Rounded rescale from a container timescale to frames.
    let scale = |v: u64, from: u32| {
        let from = u128::from(from.max(1));
        ((u128::from(v) * u128::from(rate) + from / 2) / from) as u64
    };
    let Some(m) = mp4 else {
        return Trim {
            start: AAC_PRIMING,
            ..Trim::default()
        };
    };
    if let Some((time, dur, movie_scale)) = m.edit.filter(|e| e.0 > 0) {
        let media_scale = m.media_timescale.unwrap_or(rate);
        return Trim {
            start: scale(time as u64, media_scale),
            keep: Some(scale(dur, movie_scale)).filter(|&k| k > 0),
            end: 0,
        };
    }
    if let Some((delay, _, len)) = m.smpb {
        return Trim {
            start: delay,
            keep: Some(len).filter(|&k| k > 0),
            end: 0,
        };
    }
    Trim {
        start: AAC_PRIMING,
        ..Trim::default()
    }
}

/// The trimmed length the container reports, if any. `num_frames` already excludes the delay
/// and padding Symphonia trims, except Ogg Opus, where it still counts the pre-skip (the
/// decoder, not the reader, drops it); then ours is applied.
pub(crate) fn reported_frames(
    track: &Track,
    params: &AudioCodecParameters,
    trim: Trim,
) -> Option<u64> {
    let mut n = track.num_frames?;
    if params.codec == CODEC_ID_OPUS {
        n = n.saturating_sub(track.delay.map_or(0, u64::from));
    }
    let n = n.saturating_sub(trim.start);
    Some(trim.keep.map_or(n, |k| n.min(k)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn timing(edit: Option<(i64, u64, u32)>, smpb: Option<(u64, u64, u64)>) -> Mp4Timing {
        Mp4Timing {
            media_timescale: Some(48_000),
            edit,
            smpb,
        }
    }

    #[test]
    fn aac_prefers_the_edit_list_then_itunsmpb_then_1024() {
        let t = |start, keep| Trim {
            start,
            keep,
            end: 0,
        };
        // FFmpeg: 1024 priming, 10 s at a 1000 Hz movie timescale.
        let ff = timing(Some((1024, 10_000, 1000)), Some((2112, 0, 1)));
        assert_eq!(aac(Some(&ff), 48_000), t(1024, Some(480_000)));
        // iTunes: an edit from 0 says nothing; iTunSMPB has the 2112-frame delay.
        let it = timing(Some((0, 10_000, 1000)), Some((2112, 448, 480_000)));
        assert_eq!(aac(Some(&it), 48_000), t(2112, Some(480_000)));
        assert_eq!(aac(Some(&timing(None, None)), 48_000), t(1024, None));
        assert_eq!(aac(None, 48_000), t(1024, None), "raw ADTS");
    }

    #[test]
    fn window_cuts_start_and_end() {
        let t = Trim {
            start: 1024,
            keep: Some(2000),
            end: 0,
        };
        assert_eq!(t.window(0, 1024), (1024, 1024));
        assert_eq!(t.window(1024, 1024), (0, 1024));
        assert_eq!(t.window(2048, 1024), (0, 976));
        assert_eq!(t.window(4096, 1024), (0, 0));
        assert_eq!(Trim::default().window(0, 10), (0, 10));
    }
}
