// SPDX-License-Identifier: GPL-3.0-or-later
//! Opus writer: libopus through `opusic-c`, Ogg container through `ogg`, OpusHead/OpusTags by
//! hand (RFC 7845). 48 kHz only, so the render is resampled first (SPEC-EXP-011 AC2). The
//! encoder lookahead is the pre-skip, so decoders trim it back (CLAUDE.md rule 4). Fixed
//! serial, 20 ms frames, no timestamps: output is byte-identical (ADR 0007).

use std::io::BufWriter;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use ogg::{PacketWriteEndInfo, PacketWriter};
use opusic_c::{Application, Bitrate, Channels, Encoder, SampleRate};

use crate::tags::Tags;
use crate::{RenderError, Rendered};
use lento_dsp::resample::resample;

const SERIAL: u32 = 7;
const RATE: u32 = 48_000;
/// 20 ms at 48 kHz.
const FRAME: usize = 960;

/// A library error (Debug text).
fn enc(e: impl std::fmt::Debug) -> RenderError {
    RenderError::Encode(format!("{e:?}"))
}

pub fn write(
    path: &Path,
    r: &Rendered,
    kbps: u16,
    tags: Option<&Tags>,
    cancel: &AtomicBool,
) -> Result<(), RenderError> {
    if !(32..=256).contains(&kbps) {
        return Err(RenderError::Encode(format!(
            "Opus bitrate {kbps} kbit/s is not in 32..=256"
        )));
    }
    let (channels, ch) = match r.channels {
        1 => (1usize, Channels::Mono),
        2 => (2, Channels::Stereo),
        n => {
            return Err(RenderError::Encode(format!(
                "Opus export supports 1 or 2 channels, not {n}"
            )));
        }
    };
    let mut e = Encoder::new(ch, SampleRate::Hz48000, Application::Audio).map_err(enc)?;
    e.set_bitrate(Bitrate::Value(u32::from(kbps) * 1000))
        .map_err(enc)?;
    let pre_skip = e.get_look_ahead().map_err(enc)? as usize;

    let mut pcm = resample(&r.samples, channels, r.sample_rate, RATE);
    let frames = pcm.len() / channels;
    // The lookahead delays the output: pad so every real sample is encoded, then fill the last
    // frame with silence. The end granule position trims the padding again.
    let total = (frames + pre_skip).div_ceil(FRAME) * FRAME;
    pcm.resize(total * channels, 0.0);

    let file = BufWriter::new(std::fs::File::create(path)?);
    let mut w = PacketWriter::new(file);
    let mut head = b"OpusHead".to_vec();
    head.extend([1, channels as u8]);
    head.extend((pre_skip as u16).to_le_bytes());
    head.extend(r.sample_rate.to_le_bytes());
    head.extend([0, 0, 0]); // output gain 0, mapping family 0
    w.write_packet(head, SERIAL, PacketWriteEndInfo::EndPage, 0)?;
    w.write_packet(opus_tags(tags), SERIAL, PacketWriteEndInfo::EndPage, 0)?;

    let n_packets = total / FRAME;
    let mut buf = vec![0u8; 4000];
    for (i, f) in pcm.chunks_exact(FRAME * channels).enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(RenderError::Cancelled);
        }
        let len = e.encode_float_to_slice(f, &mut buf).map_err(enc)?;
        let last = i + 1 == n_packets;
        let (end, granule) = if last {
            (PacketWriteEndInfo::EndStream, (pre_skip + frames) as u64)
        } else {
            (PacketWriteEndInfo::NormalPacket, ((i + 1) * FRAME) as u64)
        };
        w.write_packet(buf[..len].to_vec(), SERIAL, end, granule)?;
    }
    let mut out = w.into_inner();
    std::io::Write::flush(&mut out)?;
    Ok(())
}

fn opus_tags(tags: Option<&Tags>) -> Vec<u8> {
    let vendor = b"lento";
    let mut b = b"OpusTags".to_vec();
    b.extend((vendor.len() as u32).to_le_bytes());
    b.extend(vendor);
    let pairs = tags.map(Tags::pairs).unwrap_or_default();
    b.extend((pairs.len() as u32).to_le_bytes());
    for (k, v) in pairs {
        let line = format!("{k}={v}");
        b.extend((line.len() as u32).to_le_bytes());
        b.extend(line.as_bytes());
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The encoder's own cancel check (the render is already done when it runs in `export`).
    #[test]
    fn cancel_stops_the_encoder() {
        let r = Rendered {
            samples: vec![0.0; 2 * 48_000],
            sample_rate: 48_000,
            channels: 2,
        };
        let path = std::env::temp_dir().join(format!("lento-opus-cancel-{}", std::process::id()));
        let res = write(&path, &r, 128, None, &AtomicBool::new(true));
        let _ = std::fs::remove_file(&path);
        assert!(matches!(res, Err(RenderError::Cancelled)));
    }
}
