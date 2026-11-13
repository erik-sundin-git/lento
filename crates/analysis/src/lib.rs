// SPDX-License-Identifier: GPL-3.0-or-later
//! Offline analysis: waveform peaks, tempo, key.
//!
//! Pure functions over sample slices: no I/O, no threads, no platform assumptions.

mod peaks;

pub use peaks::Peaks;
