// SPDX-License-Identifier: GPL-3.0-or-later
//! MP3 writer, LAME through `mp3lame-encoder` (ADR 0007; cargo feature `mp3`, SPEC-EXP-011 AC3).
//! VBR quality 0..=9 or CBR 128..=320 kbit/s. LAME writes its Xing/LAME header (encoder delay
//! and padding) so the decoder trims back to the exact length. ID3v2.4 is written by hand
//! (title, artist, album, track). Output is byte-identical for the same input.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use mp3lame_encoder::{Bitrate, Builder, DualPcm, FlushGap, MonoPcm, Quality, VbrMode};

use crate::tags::Tags;
use crate::{Mp3Mode, RenderError, Rendered};
use lento_dsp::resample::resample;

const BLOCK: usize = 4096;
/// Sample rates MPEG-1/2/2.5 layer III can carry.
const MPEG_RATES: [u32; 9] = [
    8_000, 11_025, 12_000, 16_000, 22_050, 24_000, 32_000, 44_100, 48_000,
];

fn enc(e: impl std::fmt::Debug) -> RenderError {
    RenderError::Encode(format!("{e:?}"))
}

fn vbr_quality(q: u8) -> Result<Quality, RenderError> {
    Ok(match q {
        0 => Quality::Best,
        1 => Quality::SecondBest,
        2 => Quality::NearBest,
        3 => Quality::VeryNice,
        4 => Quality::Nice,
        5 => Quality::Good,
        6 => Quality::Decent,
        7 => Quality::Ok,
        8 => Quality::SecondWorst,
        9 => Quality::Worst,
        _ => {
            return Err(RenderError::Encode(format!(
                "MP3 VBR quality {q} is not in 0..=9"
            )));
        }
    })
}

fn cbr_rate(k: u16) -> Result<Bitrate, RenderError> {
    Ok(match k {
        128 => Bitrate::Kbps128,
        160 => Bitrate::Kbps160,
        192 => Bitrate::Kbps192,
        224 => Bitrate::Kbps224,
        256 => Bitrate::Kbps256,
        320 => Bitrate::Kbps320,
        _ => {
            return Err(RenderError::Encode(format!(
                "MP3 CBR {k} kbit/s: use 128, 160, 192, 224, 256 or 320"
            )));
        }
    })
}

pub fn write(
    path: &Path,
    r: &Rendered,
    mode: Mp3Mode,
    tags: Option<&Tags>,
    cancel: &AtomicBool,
) -> Result<(), RenderError> {
    let channels = match r.channels {
        1 => 1usize,
        2 => 2,
        n => {
            return Err(RenderError::Encode(format!(
                "MP3 export supports 1 or 2 channels, not {n}"
            )));
        }
    };
    let mut b = Builder::new()
        .ok_or_else(|| RenderError::Encode("LAME could not be initialised".into()))?;
    // MPEG has no 96 kHz, 88.2 kHz, ...: resample to 48 kHz.
    let (samples, rate) = if MPEG_RATES.contains(&r.sample_rate) {
        (std::borrow::Cow::Borrowed(&r.samples[..]), r.sample_rate)
    } else {
        (
            std::borrow::Cow::Owned(resample(&r.samples, channels, r.sample_rate, 48_000)),
            48_000,
        )
    };
    b.set_num_channels(channels as u8).map_err(enc)?;
    b.set_sample_rate(rate).map_err(enc)?;
    match mode {
        Mp3Mode::Vbr(q) => {
            b.set_vbr_mode(VbrMode::Mtrh).map_err(enc)?;
            b.set_vbr_quality(vbr_quality(q)?).map_err(enc)?;
        }
        Mp3Mode::Cbr(k) => {
            b.set_vbr_mode(VbrMode::Off).map_err(enc)?;
            b.set_brate(cbr_rate(k)?).map_err(enc)?;
        }
    }
    b.set_to_write_vbr_tag(true).map_err(enc)?;
    let mut e = b.build().map_err(enc)?;

    let mut audio = Vec::new();
    for chunk in samples.chunks(BLOCK * channels) {
        if cancel.load(Ordering::Relaxed) {
            return Err(RenderError::Cancelled);
        }
        // The wrapper writes into spare capacity: reserve the worst case first.
        audio.reserve(mp3lame_encoder::max_required_buffer_size(
            chunk.len() / channels,
        ));
        if channels == 1 {
            e.encode_to_vec(MonoPcm(chunk), &mut audio).map_err(enc)?;
        } else {
            let l: Vec<f32> = chunk.iter().step_by(2).copied().collect();
            let rr: Vec<f32> = chunk.iter().skip(1).step_by(2).copied().collect();
            e.encode_to_vec(
                DualPcm {
                    left: &l,
                    right: &rr,
                },
                &mut audio,
            )
            .map_err(enc)?;
        }
    }
    audio.reserve(7200);
    e.flush_to_vec::<FlushGap>(&mut audio).map_err(enc)?;
    // The first frame is a placeholder; replace it with the finished Xing/LAME frame.
    let mut tag = Vec::with_capacity(e.lame_tag_size());
    if e.lame_tag_encode_to_vec(&mut tag).is_none() || tag.len() > audio.len() {
        return Err(RenderError::Encode(
            "LAME did not produce the Xing/LAME header".into(),
        ));
    }
    audio[..tag.len()].copy_from_slice(&tag);

    let mut file = tags.map(id3v24).unwrap_or_default();
    file.extend_from_slice(&audio);
    std::fs::write(path, file)?;
    Ok(())
}

fn syncsafe(n: usize) -> [u8; 4] {
    [
        ((n >> 21) & 0x7f) as u8,
        ((n >> 14) & 0x7f) as u8,
        ((n >> 7) & 0x7f) as u8,
        (n & 0x7f) as u8,
    ]
}

/// ID3v2.4 tag with UTF-8 text frames; empty when there is nothing to write.
fn id3v24(t: &Tags) -> Vec<u8> {
    let mut frames = Vec::new();
    let track = t.track.map(|n| n.to_string());
    for (id, text) in [
        ("TIT2", t.title.as_deref()),
        ("TPE1", t.artist.as_deref()),
        ("TALB", t.album.as_deref()),
        ("TRCK", track.as_deref()),
    ] {
        if let Some(text) = text {
            frames.extend_from_slice(id.as_bytes());
            frames.extend_from_slice(&syncsafe(text.len() + 1));
            frames.extend_from_slice(&[0, 0, 3]); // flags, then encoding 3 = UTF-8
            frames.extend_from_slice(text.as_bytes());
        }
    }
    if frames.is_empty() {
        return Vec::new();
    }
    let mut out = b"ID3\x04\x00\x00".to_vec();
    out.extend_from_slice(&syncsafe(frames.len()));
    out.extend_from_slice(&frames);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The encoder's own cancel check (the render is already done when it runs in `export`).
    #[test]
    fn cancel_stops_the_encoder() {
        let r = Rendered {
            samples: vec![0.0; 2 * 44_100],
            sample_rate: 44_100,
            channels: 2,
        };
        let path = std::env::temp_dir().join(format!("lento-mp3-cancel-{}", std::process::id()));
        let res = write(&path, &r, Mp3Mode::Vbr(2), None, &AtomicBool::new(true));
        let _ = std::fs::remove_file(&path);
        assert!(matches!(res, Err(RenderError::Cancelled)));
    }
}
