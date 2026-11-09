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
            Some(k) => self.start.saturating_add(k).saturating_sub(at).min(len),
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
///
/// Every value comes from an untrusted file. A start or end trim over one second
/// (`sample_rate` frames) is bogus: it is ignored and the codec default applies instead
/// (`SongInfo` has no warnings field, so this is silent). The result never trims more than
/// the stream's frame count, when the container states it.
pub(crate) fn plan(
    track: &Track,
    params: &AudioCodecParameters,
    mp4: Option<&Mp4Timing>,
    mkv_padding_ns: Option<i64>,
) -> Trim {
    let rate = params.sample_rate.unwrap_or(0);
    let mut trim = plan_unclamped(track, params, mp4, mkv_padding_ns, rate);
    if let Some(n) = track.num_frames {
        trim.start = trim.start.min(n);
        trim.end = trim.end.min(n - trim.start);
        trim.keep = trim.keep.map(|k| k.min(n - trim.start));
    }
    trim
}

fn plan_unclamped(
    track: &Track,
    params: &AudioCodecParameters,
    mp4: Option<&Mp4Timing>,
    mkv_padding_ns: Option<i64>,
    rate: u32,
) -> Trim {
    let limit = u64::from(rate);
    if let Some(end) = mkv_padding_ns.filter(|&ns| ns > 0).and_then(|ns| {
        let f = (i128::from(ns) * i128::from(rate) + 500_000_000) / 1_000_000_000;
        u64::try_from(f).ok().filter(|&f| f <= limit)
    }) {
        return Trim {
            end,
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
/// An edit starting at 0 records no priming, so it is no better than none. A start over one
/// second, or a zero timescale, makes the source bogus and the next one is tried.
fn aac(mp4: Option<&Mp4Timing>, rate: u32) -> Trim {
    let limit = u64::from(rate);
    // Rounded rescale from a container timescale to frames; a zero timescale is absent.
    let scale = |v: u64, from: u32| -> Option<u64> {
        if from == 0 {
            return None;
        }
        let from = u128::from(from);
        u64::try_from((u128::from(v) * u128::from(rate) + from / 2) / from).ok()
    };
    let default = Trim {
        start: AAC_PRIMING,
        ..Trim::default()
    };
    let Some(m) = mp4 else { return default };
    let edit = m
        .edit
        .filter(|e| e.0 > 0)
        .and_then(|(time, dur, movie_scale)| {
            let media_scale = m.media_timescale.filter(|&t| t > 0).unwrap_or(rate);
            let start = scale(u64::try_from(time).ok()?, media_scale).filter(|&s| s <= limit)?;
            let keep = scale(dur, movie_scale)?;
            Some(Trim {
                start,
                keep: Some(keep).filter(|&k| k > 0),
                end: 0,
            })
        });
    if let Some(t) = edit {
        return t;
    }
    if let Some((delay, _, len)) = m.smpb.filter(|s| s.0 <= limit) {
        return Trim {
            start: delay,
            keep: Some(len).filter(|&k| k > 0),
            end: 0,
        };
    }
    default
}

/// The pre-skip of an `OpusHead` (Ogg's packet, Matroska's `CodecPrivate`), in 48 kHz frames.
pub(crate) fn opus_pre_skip(extra_data: Option<&[u8]>) -> Option<u64> {
    let h = extra_data?;
    (h.get(..8)? == b"OpusHead").then_some(())?;
    Some(u64::from(u16::from_le_bytes(
        h.get(10..12)?.try_into().ok()?,
    )))
}

/// Frames (at 48 kHz) in an Opus packet, from its table-of-contents byte (RFC 6716 §3.1).
pub(crate) fn opus_packet_frames(p: &[u8]) -> Option<u64> {
    let toc = *p.first()?;
    let config = toc >> 3;
    let per_frame: u64 = match config {
        0..=11 => [480, 960, 1920, 2880][usize::from(config % 4)],
        12..=15 => [480, 960][usize::from(config % 2)],
        _ => [120, 240, 480, 960][usize::from(config % 4)],
    };
    let count = match toc & 3 {
        0 => 1,
        1 | 2 => 2,
        _ => u64::from(*p.get(1)? & 0x3f),
    };
    Some(per_frame * count)
}

/// Ogg Opus pre-skip longer than the first packet: the libopus adapter clears that packet
/// and forgets the rest. `first_len` is the first packet's frames at `rate`, `decoded_len`
/// what the adapter returned of it. Returns the frames still to drop, at `rate`.
pub(crate) fn opus_pre_skip_remainder(
    pre_skip_48k: u64,
    rate: u32,
    first_len: u64,
    decoded_len: u64,
) -> u64 {
    if decoded_len != 0 {
        return 0;
    }
    (pre_skip_48k * u64::from(rate) / 48_000).saturating_sub(first_len)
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
    let n = n.saturating_sub(trim.start).saturating_sub(trim.end);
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

    #[test]
    fn bogus_aac_values_fall_back() {
        let default = Trim {
            start: AAC_PRIMING,
            ..Trim::default()
        };
        // media_time 0x7fffffff at 48 kHz is over a second: ignored.
        let t = timing(Some((0x7fff_ffff, 1000, 1000)), None);
        assert_eq!(aac(Some(&t), 48_000), default);
        // iTunSMPB delay ffffffff: ignored.
        let t = timing(None, Some((0xffff_ffff, 0, 480_000)));
        assert_eq!(aac(Some(&t), 48_000), default);
        // A zero movie timescale makes the edit absent, then iTunSMPB applies.
        let t = timing(Some((1024, 1000, 0)), Some((2112, 0, 480_000)));
        assert_eq!(
            aac(Some(&t), 48_000),
            Trim {
                start: 2112,
                keep: Some(480_000),
                end: 0
            }
        );
        // A zero media timescale means "absent" too: the sample rate stands in.
        let mut t = timing(Some((1024, 1000, 1000)), None);
        t.media_timescale = Some(0);
        assert_eq!(aac(Some(&t), 48_000).start, 1024);
        // Overflowing durations and negative times do not panic.
        let t = timing(Some((i64::MAX, u64::MAX, 1)), None);
        assert_eq!(aac(Some(&t), 48_000), default);
        let t = timing(Some((1024, u64::MAX, 1)), None);
        let _ = aac(Some(&t), u32::MAX);
    }

    #[test]
    fn window_does_not_overflow() {
        let t = Trim {
            start: u64::MAX,
            keep: Some(u64::MAX),
            end: u64::MAX,
        };
        assert_eq!(t.window(0, 100), (100, 100));
        assert_eq!(t.window(u64::MAX, u64::MAX), (0, 0));
    }

    #[test]
    fn opus_pre_skip_helpers() {
        let mut head = b"OpusHead\x01\x02".to_vec();
        head.extend(312u16.to_le_bytes());
        assert_eq!(opus_pre_skip(Some(&head)), Some(312));
        assert_eq!(opus_pre_skip(Some(&head[..11])), None);
        assert_eq!(opus_pre_skip(Some(b"NotOpus.....")), None);
        assert_eq!(opus_pre_skip(None), None);
        // CELT 2.5 ms, one frame; CELT 20 ms code 3 with 6 frames; truncated.
        assert_eq!(opus_packet_frames(&[0x80]), Some(120));
        assert_eq!(opus_packet_frames(&[0x9b, 6]), Some(960 * 6));
        assert_eq!(opus_packet_frames(&[0x9b]), None);
        assert_eq!(opus_packet_frames(&[]), None);
        // 312 frames of pre-skip, 120-frame first packet fully cleared: 192 remain.
        assert_eq!(opus_pre_skip_remainder(312, 48_000, 120, 0), 192);
        assert_eq!(opus_pre_skip_remainder(312, 48_000, 960, 648), 0);
    }
}
