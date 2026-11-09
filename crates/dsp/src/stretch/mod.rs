// SPDX-License-Identifier: GPL-3.0-or-later
//! Time-stretch and pitch shift behind an engine-agnostic [`Stretcher`] trait
//! (SPEC-PLAY-020/021/030/040, ADR 0001).
//!
//! Real-time rules (CLAUDE.md rule 3): build an instance with its constructor and call
//! [`warm_up`] on a non-real-time thread, then move it to the DSP thread. Methods marked
//! `rt-critical` are then allocation-free, lock-free and never panic.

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

/// An engine-agnostic time-stretcher and pitch shifter (pull model). Audio is
/// non-interleaved: one slice per channel, all of the same length.
pub trait Stretcher: Send {
    /// The fixed settings of this instance.
    fn config(&self) -> StretchConfig;

    /// Rebuild for new settings. Allocates; never call on a real-time thread, and call
    /// [`warm_up`] again afterwards.
    fn configure(&mut self, cfg: StretchConfig) -> Result<(), StretchError>;

    /// Set playback speed (1.0 = original, 0.5 = half speed), clamped to [`SPEED_RANGE`].
    /// `rt-critical` for every engine unless its docs say otherwise.
    fn set_speed(&mut self, speed: f64);

    /// Set the pitch shift in cents, clamped to ±[`MAX_PITCH_CENTS`]. `rt-critical`.
    fn set_pitch_cents(&mut self, cents: f64);

    /// Alignment values for real-time mode. `rt-critical`.
    fn latency(&self) -> Latency;

    /// Input frames needed before more output can appear. `rt-critical`.
    fn samples_required(&self) -> usize;

    /// Offline mode only: a first pass over the whole input. Engines that need no such pass
    /// ignore it.
    fn study(&mut self, _input: &[&[f32]], _last: bool) {}

    /// Offline mode: the total input length, when known. Engines may ignore it.
    fn set_expected_input_duration(&mut self, _frames: usize) {}

    /// Push input. `last` marks the end of the stream. Input with the wrong channel count
    /// is ignored. `rt-critical` after [`warm_up`].
    fn process(&mut self, input: &[&[f32]], last: bool);

    /// Output frames ready to retrieve, or `None` once everything has been retrieved after
    /// `last`. `rt-critical`.
    fn available(&self) -> Option<usize>;

    /// Pull up to `output[0].len()` frames and return how many were written. Returns 0 for
    /// the wrong channel count. `rt-critical`.
    fn retrieve(&mut self, output: &mut [&mut [f32]]) -> usize;

    /// Clear all audio state and keep the settings. May allocate: not for the real-time
    /// thread. Swap in a spare instance that was reset off-thread instead (ADR 0001 §4).
    fn reset(&mut self);
}

/// Input frames of silence fed by [`warm_up`]: well past the ~10 blocks of 512 frames in
/// which Rubber Band R3 does its lazy allocation (ADR 0001 §4).
const WARM_UP_FRAMES: usize = 16_384;

/// Prime `s` off the real-time thread so that `process`/`retrieve` stop allocating: set
/// speed and pitch first, then call this, then hand the instance to the DSP thread. Feeds
/// silence, discards the output and resets, so the caller still applies [`Latency`].
/// Allocates. Does nothing in [`ProcessMode::Offline`], which never runs in real time.
pub fn warm_up<S: Stretcher + ?Sized>(s: &mut S) {
    let cfg = s.config();
    if cfg.mode == ProcessMode::Offline {
        return;
    }
    let block = cfg.max_block.clamp(1, WARM_UP_FRAMES);
    let silence = vec![0.0f32; block];
    let mut sink = vec![vec![0.0f32; block]; cfg.channels];
    let input = vec![silence.as_slice(); cfg.channels];
    let mut fed = 0;
    while fed < WARM_UP_FRAMES {
        s.process(&input, false);
        fed += block;
        while s.available().is_some_and(|a| a > 0) {
            let mut out: Vec<&mut [f32]> = sink.iter_mut().map(Vec::as_mut_slice).collect();
            s.retrieve(&mut out);
        }
    }
    s.reset();
}
