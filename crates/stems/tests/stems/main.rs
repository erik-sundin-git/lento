// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for lento-stems (SPEC-DSP-041 AC1-AC3).
#![allow(clippy::unwrap_used)] // Tests panic on purpose.

mod cache;
mod chunk;
#[cfg(unix)]
mod external;
mod fake;
mod job;
mod models;
#[cfg(feature = "onnx")]
mod onnx;

use lento_decode::Pcm;
use std::path::Path;

/// Stereo test song of `secs` seconds at 44.1 kHz, decoded from a WAV written by the test.
pub fn song(dir: &Path, secs: f32) -> Pcm {
    let path = dir.join("in.wav");
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 44100,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    for i in 0..(44100.0 * secs) as usize {
        let t = i as f32 / 44100.0;
        w.write_sample(((t * 440.0 * std::f32::consts::TAU).sin() * 12000.0) as i16)
            .unwrap();
        w.write_sample(((t * 660.0 * std::f32::consts::TAU).sin() * 9000.0) as i16)
            .unwrap();
    }
    w.finalize().unwrap();
    lento_decode::open(&path).unwrap().decode(|_| {}).unwrap()
}
