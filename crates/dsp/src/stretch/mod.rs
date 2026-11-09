// SPDX-License-Identifier: GPL-3.0-or-later
//! Time-stretch and pitch shift (SPEC-PLAY-020/021/030/040, ADR 0001).

mod ffi;
mod rubberband;

pub use rubberband::{RubberBand, RubberBandEngine};

use std::fmt;

/// Speeds outside this range are clamped (SPEC-PLAY-020 AC1: 20%–200%).
pub const SPEED_RANGE: (f64, f64) = (0.2, 2.0);
/// Pitch shifts outside ± this many cents are clamped (SPEC-PLAY-030 AC4).
pub const MAX_PITCH_CENTS: f64 = 1250.0;
/// Most channels a stretcher accepts, so channel-pointer arrays live on the stack.
pub const MAX_CHANNELS: usize = 8;

/// How the stretcher is driven.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessMode {
    /// Streaming, for live playback. Align with [`Latency`].
    RealTime,
    /// Studied mode for export: call [`Stretcher::study`] on the whole input first. The
    /// output is exactly `round(len / speed)` frames and needs no alignment (ADR 0001 §5).
    Offline,
}

/// Fixed settings of a stretcher instance. Changing any of them needs a new instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StretchConfig {
    /// Sample rate in Hz.
    pub sample_rate: u32,
    /// Channel count, `1..=MAX_CHANNELS`.
    pub channels: usize,
    /// Largest block passed to `process` at once; longer input is split internally.
    pub max_block: usize,
    /// Real-time or offline processing.
    pub mode: ProcessMode,
}

/// Real-time alignment: feed `start_pad` frames of silence before the input, then drop the
/// first `start_delay` output frames (ADR 0001 §5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Latency {
    /// Input frames of silence to feed first.
    pub start_pad: usize,
    /// Output frames to discard before the first real output frame.
    pub start_delay: usize,
}

/// Why a stretcher could not be built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StretchError {
    /// The configuration is out of range (the message says which field).
    InvalidConfig(&'static str),
    /// The engine failed to create an instance.
    EngineFailed,
}

impl fmt::Display for StretchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidConfig(what) => write!(f, "invalid stretcher config: {what}"),
            Self::EngineFailed => f.write_str("time-stretch engine failed to create an instance"),
        }
    }
}

impl std::error::Error for StretchError {}
