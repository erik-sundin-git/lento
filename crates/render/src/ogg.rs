// SPDX-License-Identifier: GPL-3.0-or-later
//! Ogg Vorbis writer (aoTuV libvorbis through `vorbis_rs`), VBR quality 0..=10 (SPEC-EXP-011
//! AC1). Fixed stream serial and no timestamps, so the output is byte-identical (ADR 0007).

use std::io::BufWriter;
use std::num::{NonZeroU8, NonZeroU32};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use vorbis_rs::{VorbisBitrateManagementStrategy, VorbisEncoderBuilder};

use crate::tags::Tags;
use crate::{RenderError, Rendered};

const SERIAL: i32 = 0x5eed;
const BLOCK: usize = 4096;

fn enc(e: impl std::fmt::Display) -> RenderError {
    RenderError::Encode(e.to_string())
}

pub fn write(
    path: &Path,
    r: &Rendered,
    quality: u8,
    tags: Option<&Tags>,
    cancel: &AtomicBool,
) -> Result<(), RenderError> {
    if quality > 10 {
        return Err(enc(format!("Ogg quality {quality} is not in 0..=10")));
    }
    let channels = r.channels as usize;
    let rate = NonZeroU32::new(r.sample_rate).ok_or_else(|| enc("sample rate 0"))?;
    let ch =
        NonZeroU8::new(u8::try_from(r.channels).map_err(enc)?).ok_or_else(|| enc("0 channels"))?;
    let file = BufWriter::new(std::fs::File::create(path)?);
    let mut b = VorbisEncoderBuilder::new_with_serial(rate, ch, file, SERIAL);
    b.bitrate_management_strategy(VorbisBitrateManagementStrategy::QualityVbr {
        target_quality: f32::from(quality) / 10.0,
    });
    if let Some(t) = tags {
        b.comment_tags(t.pairs()).map_err(enc)?;
    }
    let mut e = b.build().map_err(enc)?;
    let mut planar = vec![Vec::<f32>::with_capacity(BLOCK); channels];
    for chunk in r.samples.chunks(BLOCK * channels) {
        if cancel.load(Ordering::Relaxed) {
            return Err(RenderError::Cancelled);
        }
        for p in &mut planar {
            p.clear();
        }
        for frame in chunk.chunks_exact(channels) {
            for (p, s) in planar.iter_mut().zip(frame) {
                p.push(*s);
            }
        }
        e.encode_audio_block(&planar).map_err(enc)?;
    }
    let mut out = e.finish().map_err(enc)?;
    std::io::Write::flush(&mut out)?;
    Ok(())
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
        let path = std::env::temp_dir().join(format!("lento-ogg-cancel-{}", std::process::id()));
        let res = write(&path, &r, 6, None, &AtomicBool::new(true));
        let _ = std::fs::remove_file(&path);
        assert!(matches!(res, Err(RenderError::Cancelled)));
    }
}
