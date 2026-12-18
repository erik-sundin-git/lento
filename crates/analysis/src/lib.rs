// SPDX-License-Identifier: GPL-3.0-or-later
//! Offline analysis: waveform peaks, tempo, beats, downbeat, key.
//!
//! No I/O, no threads, no platform assumptions. `PeakPyramid` is lock-free and may be
//! filled by one thread while others read it. [`analyze`] is pure and deterministic.

mod analyze;
mod beats;
mod downbeat;
mod key;
mod onset;
mod peaks;
mod pyramid;
mod stft;
mod tempo;

pub use analyze::{ALGO_VERSION, Analysis, Cancelled, Config, Key, Mode, Tempo, analyze};

pub use peaks::Peaks;
pub use pyramid::{BASE_FRAMES, FACTOR, PeakPyramid, TOP_BUCKETS};
