// SPDX-License-Identifier: GPL-3.0-or-later
//! FLAC writer (flacenc, single-threaded so output is deterministic) with a Vorbis comment.

use std::path::Path;

use flacenc::bitsink::ByteSink;
use flacenc::component::{BitRepr, MetadataBlockData};
use flacenc::config::Encoder;
use flacenc::error::Verify;
use flacenc::source::MemSource;

use crate::quant::{Dither, quantize};
use crate::tags::Tags;
use crate::{Format, RenderError, Rendered};

fn enc(e: impl std::fmt::Display) -> RenderError {
    RenderError::Encode(e.to_string())
}

pub fn write(
    path: &Path,
    r: &Rendered,
    format: Format,
    dither: Dither,
    tags: Option<&Tags>,
) -> Result<(), RenderError> {
    let bits = format.int_bits().unwrap_or(16);
    let samples = quantize(&r.samples, bits, dither);
    let src = MemSource::from_samples(
        &samples,
        r.channels as usize,
        bits as usize,
        r.sample_rate as usize,
    );
    let mut config = Encoder::default();
    config.multithread = false;
    let config = config.into_verified().map_err(|(_, e)| enc(e))?;
    let mut stream =
        flacenc::encode_with_fixed_block_size(&config, src, config.block_size).map_err(enc)?;
    if let Some(t) = tags.filter(|t| !t.pairs().is_empty()) {
        stream.add_metadata_block(
            MetadataBlockData::new_unknown(4, &vorbis_comment(t)).map_err(enc)?,
        );
    }
    let mut sink = ByteSink::new();
    stream.write(&mut sink).map_err(enc)?;
    // flacenc records the short last block as STREAMINFO's minimum block size, which makes
    // some decoders (Symphonia) treat the stream as variable-block. The spec excludes the last
    // block from the minimum, so set min = max.
    let mut bytes = sink.as_slice().to_vec();
    let max = [bytes[10], bytes[11]];
    bytes[8..10].copy_from_slice(&max);
    std::fs::write(path, bytes)?;
    Ok(())
}

fn vorbis_comment(tags: &Tags) -> Vec<u8> {
    let vendor = b"slowdown";
    let pairs = tags.pairs();
    let mut b = (vendor.len() as u32).to_le_bytes().to_vec();
    b.extend_from_slice(vendor);
    b.extend_from_slice(&(pairs.len() as u32).to_le_bytes());
    for (k, v) in pairs {
        let line = format!("{k}={v}");
        b.extend_from_slice(&(line.len() as u32).to_le_bytes());
        b.extend_from_slice(line.as_bytes());
    }
    b
}
