// SPDX-License-Identifier: GPL-3.0-or-later
//! Offline analysis: waveform peaks, tempo, key.
//!
//! No I/O, no threads, no platform assumptions. `PeakPyramid` is lock-free and may be
//! filled by one thread while others read it.

mod peaks;
mod pyramid;

pub use peaks::Peaks;
pub use pyramid::{BASE_FRAMES, FACTOR, PeakPyramid, TOP_BUCKETS};
