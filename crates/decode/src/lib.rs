// SPDX-License-Identifier: GPL-3.0-or-later
//! Audio file decoding to interleaved f32 in RAM (ADR 0002).
//!
//! [`Pcm`] holds a decoded song in RAM and is readable while it grows; [`Cursor`] seeks in it
//! sample-accurately (SPEC-PLAY-002 AC2).

// The writer side is used by the decoder, which lands in the next commit (M1-04).
#[allow(dead_code)]
mod pcm;

pub use pcm::{CHUNK_FRAMES, Cursor, Pcm};
