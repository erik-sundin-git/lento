// SPDX-License-Identifier: GPL-3.0-or-later
//! Time-stretch and pitch shift behind an engine-agnostic [`Stretcher`] trait
//! (SPEC-PLAY-020/030/040, ADR 0001).
//!
//! Real-time rules (CLAUDE.md rule 3): build an instance with its constructor and call
//! [`warm_up`] on a non-real-time thread, then move it to the DSP thread. Methods marked
//! `rt-critical` are then allocation-free, lock-free and never panic.

mod ffi;
mod onset;
mod rubberband;

pub use onset::onset_bias;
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
    /// Most frames one `process` call consumes; see [`Stretcher::process`].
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

    /// Whether [`set_speed`](Self::set_speed) and [`set_pitch_cents`](Self::set_pitch_cents)
    /// are `rt-critical` (allocation-free) after [`warm_up`]. Callers must check this before
    /// changing parameters on a real-time thread; when it is `false`, build and warm up a new
    /// instance off-thread with the new values and swap it in instead.
    fn live_changes_rt_safe(&self) -> bool;

    /// Set playback speed (1.0 = original, 0.5 = half speed), clamped to [`SPEED_RANGE`].
    /// Returns the applied value (SPEC-PLAY-020 AC1); a non-finite value is ignored and the
    /// current speed returned. `rt-critical` when [`live_changes_rt_safe`](Self::live_changes_rt_safe).
    fn set_speed(&mut self, speed: f64) -> f64;

    /// Set the pitch shift in cents, clamped to ±[`MAX_PITCH_CENTS`]. Returns the applied
    /// value; a non-finite value is ignored and the current shift returned. `rt-critical`
    /// when [`live_changes_rt_safe`](Self::live_changes_rt_safe).
    fn set_pitch_cents(&mut self, cents: f64) -> f64;

    /// The applied speed. `rt-critical`.
    fn speed(&self) -> f64;

    /// The applied pitch shift in cents. `rt-critical`.
    fn pitch_cents(&self) -> f64;

    /// Where this engine plays a transient's audible onset relative to the output frame
    /// stamped with it, in output seconds at the applied speed and pitch (negative:
    /// early). The chain places count-in clicks with it. Engines measure a table and use
    /// [`onset_bias`]. `rt-critical`: a pure function.
    fn onset_bias(&self) -> f64 {
        0.0
    }

    /// Preserve formants while shifting pitch, for vocal material (`SPEC-PLAY-030` AC6,
    /// off by default). Returns whether the engine now preserves them: the default, for
    /// engines without the option, ignores the request and returns `false`. `rt-critical`
    /// when [`Stretcher::live_changes_rt_safe`].
    fn set_formant_preserved(&mut self, _on: bool) -> bool {
        false
    }

    /// Whether formants are preserved (see [`Stretcher::set_formant_preserved`]).
    fn formant_preserved(&self) -> bool {
        false
    }

    /// Alignment values for real-time mode. `rt-critical`.
    fn latency(&self) -> Latency;

    /// Input frames needed before more output can appear. `rt-critical`.
    fn samples_required(&self) -> usize;

    /// Offline mode only: a first pass over the whole input. Engines that need no such pass
    /// ignore it.
    fn study(&mut self, _input: &[&[f32]], _last: bool) {}

    /// Offline mode: the total input length, when known. Engines may ignore it.
    fn set_expected_input_duration(&mut self, _frames: usize) {}

    /// Push input and return how many frames were consumed: at most
    /// [`StretchConfig::max_block`]. Feed longer input over several calls and retrieve the
    /// output in between; the rest of an over-long block is not consumed, and `last` then
    /// does not take effect. `last` marks the end of the stream. Input with the wrong
    /// channel count is ignored (returns 0). `rt-critical` after [`warm_up`].
    fn process(&mut self, input: &[&[f32]], last: bool) -> usize;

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

/// Prime `s` off the real-time thread so that `process`/`retrieve` stop allocating, then
/// hand the instance to the DSP thread. Feeds silence with full-size blocks at both
/// extremes of speed and pitch (so buffers reach their largest size) and at the current
/// settings, discards the output, restores the settings and resets, so the caller still
/// applies [`Latency`]. Allocates. Does nothing in [`ProcessMode::Offline`], which never
/// runs in real time.
pub fn warm_up<S: Stretcher + ?Sized>(s: &mut S) {
    let cfg = s.config();
    if cfg.mode == ProcessMode::Offline {
        return;
    }
    let (speed, cents) = (s.speed(), s.pitch_cents());
    let block = cfg.max_block.clamp(1, WARM_UP_FRAMES);
    let silence = vec![0.0f32; block];
    let mut sink = vec![vec![0.0f32; block]; cfg.channels];
    let input = vec![silence.as_slice(); cfg.channels];
    let settings = [
        (SPEED_RANGE.0, MAX_PITCH_CENTS),
        (SPEED_RANGE.1, -MAX_PITCH_CENTS),
        (speed, cents),
    ];
    for (sp, pc) in settings {
        s.set_speed(sp);
        s.set_pitch_cents(pc);
        let mut fed = 0;
        while fed < WARM_UP_FRAMES {
            fed += s.process(&input, false).max(1);
            while s.available().is_some_and(|a| a > 0) {
                let mut out: Vec<&mut [f32]> = sink.iter_mut().map(Vec::as_mut_slice).collect();
                s.retrieve(&mut out);
            }
        }
    }
    s.reset();
}

/// Block size of live playback's DSP thread, and of the default real-time export: the
/// chain's grid. Both paths use it so export matches playback (SPEC-EXP-001 AC1).
pub const LIVE_BLOCK: usize = 512;

/// The real-time stretcher live playback and the default export use: [`LIVE_BLOCK`],
/// the engine for `quality`, built at 100 % / 0 c and warmed up. Allocates heavily: call
/// it off the real-time threads.
pub fn build_live(
    sample_rate: u32,
    channels: usize,
    quality: lento_types::Quality,
) -> Result<RubberBand, StretchError> {
    let cfg = StretchConfig {
        sample_rate,
        channels,
        max_block: LIVE_BLOCK,
        mode: ProcessMode::RealTime,
    };
    let mut s = RubberBand::new(cfg, RubberBandEngine::for_quality(quality))?;
    warm_up(&mut s);
    Ok(s)
}
