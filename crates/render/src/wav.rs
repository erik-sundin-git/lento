// SPDX-License-Identifier: GPL-3.0-or-later
//! WAV writer: hound for the audio, a hand-written LIST/INFO chunk for tags.

use std::fs::{File, OpenOptions};
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;

use crate::quant::{Dither, quantize};
use crate::tags::Tags;
use crate::{Format, RenderError, Rendered};

fn enc(e: hound::Error) -> RenderError {
    RenderError::Encode(e.to_string())
}

pub fn write(
    path: &Path,
    r: &Rendered,
    format: Format,
    dither: Dither,
    tags: Option<&Tags>,
) -> Result<(), RenderError> {
    let spec = hound::WavSpec {
        channels: r.channels,
        sample_rate: r.sample_rate,
        bits_per_sample: format.int_bits().unwrap_or(32) as u16,
        sample_format: if format.int_bits().is_some() {
            hound::SampleFormat::Int
        } else {
            hound::SampleFormat::Float
        },
    };
    let mut w = hound::WavWriter::new(BufWriter::new(File::create(path)?), spec).map_err(enc)?;
    match format.int_bits() {
        Some(bits) => {
            for s in quantize(&r.samples, bits, dither) {
                w.write_sample(s).map_err(enc)?;
            }
        }
        None => {
            for &s in &r.samples {
                w.write_sample(s).map_err(enc)?;
            }
        }
    }
    w.finalize().map_err(enc)?;
    match tags {
        Some(t) if !t.pairs().is_empty() => append_info(path, t),
        _ => Ok(()),
    }
}

/// Append `LIST/INFO` after the data chunk and patch the RIFF size.
fn append_info(path: &Path, tags: &Tags) -> Result<(), RenderError> {
    let mut body = b"INFO".to_vec();
    for (key, value) in tags.pairs() {
        let id: &[u8; 4] = match key {
            "TITLE" => b"INAM",
            "ARTIST" => b"IART",
            "ALBUM" => b"IPRD",
            _ => b"ITRK",
        };
        let mut data = value.into_bytes();
        data.push(0);
        body.extend_from_slice(id);
        body.extend_from_slice(&(data.len() as u32).to_le_bytes());
        body.extend_from_slice(&data);
        if data.len() % 2 == 1 {
            body.push(0);
        }
    }
    let mut f = OpenOptions::new().read(true).write(true).open(path)?;
    let mut end = f.seek(SeekFrom::End(0))?;
    if end % 2 == 1 {
        f.write_all(&[0])?;
        end += 1;
    }
    f.write_all(b"LIST")?;
    f.write_all(&(body.len() as u32).to_le_bytes())?;
    f.write_all(&body)?;
    let total = end + 8 + body.len() as u64;
    f.seek(SeekFrom::Start(4))?;
    f.write_all(&((total - 8) as u32).to_le_bytes())?;
    Ok(())
}
