// SPDX-License-Identifier: GPL-3.0-or-later
//! The processing chain (SPEC-DSP-001, MVP stages):
//!
//! ```text
//! Source ─▶ [v1 channel matrix] ─▶ Stretcher ─▶ [v1 EQ] ─▶ [count-in] ─▶ volume ─▶ limiter ─▶ out
//! ```
//!
//! One [`Chain`] serves live playback and offline render (`SPEC-EXP-001`). It pulls
//! interleaved audio from a [`Source`] and fills interleaved output blocks of any size.
//!
//! **Block-size independence.** The stretcher is always fed whole blocks of
//! [`StretchConfig::max_block`](crate::stretch::StretchConfig::max_block) source frames,
//! and only when it has no output left, so the engine sees the same input sequence
//! whatever the caller's block size. Every ramp and fade counts frames, and a switch
//! (bypass, stretcher swap) happens at an exact frame. With the same parameter calls at the
//! same output frames, the output is identical for every block size.
//!
//! **Switches.** Bypass and stretcher swaps fade the output down over [`SWITCH_FADE_MS`],
//! switch at silence, and fade back up. The audible content can jump by the stretcher's
//! buffering (tens of ms), like a seek, but never clicks (SPEC-PLAY-041 AC2). Before the
//! first output frame they apply at once, so a render can start bypassed.
//!
//! **Live speed and pitch.** When [`Stretcher::live_changes_rt_safe`] is true, the chain
//! passes changes to the engine at once (the engine smooths them). When it is false
//! (Rubber Band R2), the chain only stores the new values and never calls into the engine
//! from `process`; [`Chain::stretch_change_pending`] then reports true, and the owner must
//! build and warm up a new instance with [`Chain::speed`]/[`Chain::pitch`] off-thread and
//! hand it over with [`Chain::swap_stretcher`].

use crate::limiter::Limiter;
use crate::ramp::Ramp;
use crate::stretch::{MAX_CHANNELS, ProcessMode, Stretcher};
use slowdown_types::{Pitch, Speed};

/// Volume changes glide over this many ms (SPEC-PLAY-050 AC2, SPEC-DSP-002).
pub const VOLUME_RAMP_MS: f64 = 20.0;
/// Length of each half (down, then up) of a bypass or stretcher-swap fade, in ms.
pub const SWITCH_FADE_MS: f64 = 5.0;

/// Result of one [`Source::read`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceRead {
    /// This many whole frames (at least 1) were written to the start of `out`.
    Frames(usize),
    /// Audio at the read position is not available yet; nothing was consumed.
    NotReady,
    /// The stream has ended; no more frames will come.
    End,
}

/// The audio the chain plays: the loop/transport reader over the decoded song (stage 3 of
/// SPEC-DSP-001). The engine implements it over `decode::Cursor`; loop crossfades happen
/// here, before the stretcher (CLAUDE.md rule 4).
pub trait Source: Send {
    /// `rt-critical`. Read the next whole interleaved frames into `out` (whose length is a
    /// multiple of the chain's channel count). Must not block, allocate or lock.
    fn read(&mut self, out: &mut [f32]) -> SourceRead;
}

/// What one [`Chain::process`] call produced.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rendered {
    /// Frames written to the start of `out`. Equals the requested frames unless `ended`.
    pub frames: usize,
    /// Of those, frames of silence written because the source was not ready (underrun).
    pub starved: usize,
    /// The stream is finished, including the limiter's delay: later calls return 0 frames.
    pub ended: bool,
}

/// Why a stretcher could not be swapped in; the instance is handed back.
#[derive(Debug)]
pub enum SwapError<S> {
    /// A swap is still in progress, or the retired instance was not taken yet
    /// ([`Chain::take_retired`]).
    Busy(S),
    /// Its sample rate, channel count or block size differs from the current one.
    Mismatch(S),
}

/// The MVP processing chain. See the module docs.
#[derive(Debug)]
pub struct Chain<Src, S> {
    source: Src,
    stretcher: S,
    channels: usize,
    block: usize,
    /// Interleaved read buffer, `block * channels`.
    read_buf: Vec<f32>,
    /// Planar staging for stretcher input, output and discarded output: `block` per channel.
    input: Vec<f32>,
    work: Vec<f32>,
    spare: Vec<f32>,
    zeros: Vec<f32>,
    /// Frames staged in `input`, and how many of them the bypass path has played.
    in_fill: usize,
    played: usize,
    source_ended: bool,
    /// `last` was sent to the stretcher.
    input_done: bool,
    ended: bool,
    /// Real-time alignment still to do (ADR 0001 §5).
    pad_left: usize,
    drop_left: usize,
    speed: Speed,
    pitch: Pitch,
    volume_db: f32,
    volume: Ramp,
    volume_len: u32,
    /// Switch fade: 1 = open; heads for 0 while a switch is pending.
    fade: Ramp,
    fade_len: u32,
    /// Bypass as applied, and as requested.
    bypass_active: bool,
    bypass: bool,
    incoming: Option<S>,
    retired: Option<S>,
    started: bool,
    limiter: Limiter,
    /// Silent frames still to push through the limiter after the stream ended.
    tail_left: usize,
    finished: bool,
    gain_reduction_db: f32,
}

/// `rt-critical`. Per-channel sub-slices `range` of a planar buffer with `block` frames per
/// channel.
fn planes_mut(
    buf: &mut [f32],
    block: usize,
    range: std::ops::Range<usize>,
) -> [&mut [f32]; MAX_CHANNELS] {
    let mut arr: [&mut [f32]; MAX_CHANNELS] = Default::default();
    for (slot, plane) in arr.iter_mut().zip(buf.chunks_mut(block)) {
        *slot = &mut plane[range.clone()];
    }
    arr
}

fn planes(buf: &[f32], block: usize, range: std::ops::Range<usize>) -> [&[f32]; MAX_CHANNELS] {
    let mut arr: [&[f32]; MAX_CHANNELS] = Default::default();
    for (slot, plane) in arr.iter_mut().zip(buf.chunks(block)) {
        *slot = &plane[range.clone()];
    }
    arr
}

fn ms_to_frames(ms: f64, sample_rate: u32) -> u32 {
    (ms * f64::from(sample_rate) / 1000.0).round() as u32
}

impl<Src: Source, S: Stretcher> Chain<Src, S> {
    /// Build a chain at speed 100%, no pitch shift, 0 dB, not bypassed. The channel count,
    /// rate and block size come from `stretcher.config()`; `stretcher` must already be
    /// warmed up ([`crate::stretch::warm_up`]) for real-time use. Allocates: call it off
    /// the real-time thread.
    pub fn new(source: Src, stretcher: S) -> Self {
        let cfg = stretcher.config();
        let (channels, block) = (cfg.channels, cfg.max_block);
        let mut chain = Self {
            source,
            stretcher,
            channels,
            block,
            read_buf: vec![0.0; block * channels],
            input: vec![0.0; block * channels],
            work: vec![0.0; block * channels],
            spare: vec![0.0; block * channels],
            zeros: vec![0.0; block],
            in_fill: 0,
            played: 0,
            source_ended: false,
            input_done: false,
            ended: false,
            pad_left: 0,
            drop_left: 0,
            speed: Speed::NORMAL,
            pitch: Pitch::ZERO,
            volume_db: 0.0,
            volume: Ramp::new(1.0),
            volume_len: ms_to_frames(VOLUME_RAMP_MS, cfg.sample_rate),
            fade: Ramp::new(1.0),
            fade_len: ms_to_frames(SWITCH_FADE_MS, cfg.sample_rate),
            bypass_active: false,
            bypass: false,
            incoming: None,
            retired: None,
            started: false,
            limiter: Limiter::new(cfg.sample_rate, channels),
            tail_left: 0,
            finished: false,
            gain_reduction_db: 0.0,
        };
        chain.tail_left = chain.limiter.latency();
        chain.prime();
        chain.apply_stretch_params();
        chain
    }

    /// `rt-critical`. Fill `out` (interleaved; a trailing partial frame is left untouched)
    /// and report what was written. Never allocates, locks or blocks.
    pub fn process(&mut self, out: &mut [f32]) -> Rendered {
        let ch = self.channels;
        let total = out.len() / ch;
        let mut r = Rendered::default();
        while r.frames < total && !self.finished {
            if self.switch_pending() && !self.started {
                self.apply_switches();
            }
            if self.switch_pending() {
                if self.fade.target() != 0.0 {
                    self.fade.set(0.0, self.fade_len);
                }
                if self.fade.remaining() == 0 {
                    self.apply_switches();
                    self.fade.set(1.0, self.fade_len);
                }
            } else if self.fade.target() != 1.0 {
                // The switch was called off mid-fade: open again from where we are.
                self.fade.set(1.0, self.fade_len);
            }
            let mut n = (total - r.frames).min(self.block);
            if self.fade.target() == 0.0 {
                n = n.min(self.fade.remaining());
            }
            let (got, starved) = if self.ended {
                // Flush the limiter's delay with silence.
                let k = n.min(self.tail_left);
                self.starve(0, k);
                self.tail_left -= k;
                self.finished = self.tail_left == 0;
                (k, 0)
            } else {
                self.pull(n)
            };
            for i in 0..got {
                let g = self.fade.next() * self.volume.next();
                let frame = &mut out[(r.frames + i) * ch..(r.frames + i + 1) * ch];
                for (c, o) in frame.iter_mut().enumerate() {
                    *o = self.work[c * self.block + i] * g;
                }
                self.limiter.process(frame);
            }
            self.started |= got > 0;
            r.frames += got;
            r.starved += starved;
        }
        self.gain_reduction_db = self.limiter.take_gain_reduction_db();
        r.ended = self.finished;
        r
    }

    /// Switch the output limiter on (the default) or off; off, samples are hard-clamped to
    /// ±1.0 instead (SPEC-DSP-030 AC5, SPEC-DSP-031). `rt-critical`.
    pub fn set_limiter(&mut self, on: bool) {
        self.limiter.set_enabled(on);
    }

    /// Whether the limiter is on.
    pub fn limiter(&self) -> bool {
        self.limiter.enabled()
    }

    /// The highest limiter gain reduction during the last [`Chain::process`] call, in dB
    /// (SPEC-DSP-030 AC4; compare with [`crate::limiter::CLIP_INDICATOR_DB`]).
    pub fn gain_reduction_db(&self) -> f32 {
        self.gain_reduction_db
    }

    /// Output delay of the chain in frames, after the stretcher's own alignment: the
    /// limiter look-ahead (SPEC-DSP-030 AC3). Position reporting adds it (SPEC-PLAY-012).
    pub fn latency_frames(&self) -> usize {
        self.limiter.latency()
    }

    /// Set the playback speed. Passed to the engine at once when its live changes are
    /// real-time safe; otherwise only stored (see [`Chain::stretch_change_pending`]).
    /// `rt-critical`.
    pub fn set_speed(&mut self, speed: Speed) {
        self.speed = speed;
        self.apply_stretch_params();
    }

    /// Set the pitch shift; same rules as [`Chain::set_speed`]. `rt-critical`.
    pub fn set_pitch(&mut self, pitch: Pitch) {
        self.pitch = pitch;
        self.apply_stretch_params();
    }

    /// Set the volume in dB, from `f32::NEG_INFINITY` (mute) to 0 dB; higher values are
    /// clamped to 0 dB and NaN is ignored (SPEC-PLAY-050). Glides over [`VOLUME_RAMP_MS`].
    /// `rt-critical`.
    pub fn set_volume_db(&mut self, db: f32) {
        if db.is_nan() {
            return;
        }
        self.volume_db = db.min(0.0);
        let gain = 10f32.powf(self.volume_db / 20.0);
        self.volume.set(gain, self.volume_len);
    }

    /// Turn process bypass on or off (SPEC-PLAY-041): the source plays unprocessed (no
    /// stretch or pitch; volume and the output stage still apply). Speed and pitch stay
    /// stored. The switch fades over 2 × [`SWITCH_FADE_MS`]. `rt-critical`.
    pub fn set_bypass(&mut self, on: bool) {
        self.bypass = on;
    }

    /// Hand over a warmed-up stretcher (new quality, or new speed/pitch for an engine
    /// without real-time-safe live changes). It is switched in under a fade, primed for
    /// alignment, and given the chain's speed and pitch if its live changes are real-time
    /// safe. The old instance waits in [`Chain::take_retired`]. `rt-critical`.
    ///
    /// # Errors
    /// Hands `new` back if a swap is in progress or the retired one was not taken, or if
    /// its sample rate, channels or block size differ.
    pub fn swap_stretcher(&mut self, new: S) -> Result<(), SwapError<S>> {
        let (a, b) = (self.stretcher.config(), new.config());
        if (a.sample_rate, a.channels, a.max_block) != (b.sample_rate, b.channels, b.max_block) {
            return Err(SwapError::Mismatch(new));
        }
        if self.incoming.is_some() || self.retired.is_some() {
            return Err(SwapError::Busy(new));
        }
        self.incoming = Some(new);
        Ok(())
    }

    /// The stretcher replaced by the last completed swap. Take it and drop it off the
    /// real-time thread (dropping frees memory). `rt-critical`.
    pub fn take_retired(&mut self) -> Option<S> {
        self.retired.take()
    }

    /// True when the stored speed or pitch differs from the engine's and the engine cannot
    /// change live: swap in a new instance built with [`Chain::speed`] and [`Chain::pitch`].
    pub fn stretch_change_pending(&self) -> bool {
        !self.stretcher.live_changes_rt_safe()
            && ((self.stretcher.speed() - self.speed.ratio()).abs() > 1e-9
                || (self.stretcher.pitch_cents() - f64::from(self.pitch.total_cents())).abs()
                    > 1e-9)
    }

    /// The stored speed.
    pub fn speed(&self) -> Speed {
        self.speed
    }

    /// The stored pitch shift.
    pub fn pitch(&self) -> Pitch {
        self.pitch
    }

    /// The volume target in dB.
    pub fn volume_db(&self) -> f32 {
        self.volume_db
    }

    /// Whether bypass is requested.
    pub fn bypass(&self) -> bool {
        self.bypass
    }

    /// The current stretcher, e.g. to [`Stretcher::study`] the input before an offline
    /// render.
    pub fn stretcher_mut(&mut self) -> &mut S {
        &mut self.stretcher
    }

    /// The source, e.g. for the transport to seek.
    pub fn source_mut(&mut self) -> &mut Src {
        &mut self.source
    }

    fn switch_pending(&self) -> bool {
        self.bypass != self.bypass_active || self.incoming.is_some()
    }

    /// Reset the real-time alignment for a fresh stretcher instance.
    fn prime(&mut self) {
        (self.pad_left, self.drop_left) = match self.stretcher.config().mode {
            ProcessMode::RealTime => {
                let lat = self.stretcher.latency();
                (lat.start_pad, lat.start_delay)
            }
            ProcessMode::Offline => (0, 0),
        };
        self.input_done = false;
    }

    fn apply_stretch_params(&mut self) {
        if self.stretcher.live_changes_rt_safe() {
            let (speed, cents) = if self.bypass_active {
                (1.0, 0.0)
            } else {
                (self.speed.ratio(), f64::from(self.pitch.total_cents()))
            };
            self.stretcher.set_speed(speed);
            self.stretcher.set_pitch_cents(cents);
        }
    }

    /// Apply pending switches; called at silence (or before the first frame).
    fn apply_switches(&mut self) {
        if let Some(new) = self.incoming.take() {
            self.retired = Some(std::mem::replace(&mut self.stretcher, new));
            self.prime();
        } else if self.bypass_active && !self.bypass {
            // Its buffered output is from before the bypass: drop it and the alignment.
            self.discard_output();
            self.drop_left = 0;
        }
        self.bypass_active = self.bypass;
        self.apply_stretch_params();
    }

    /// `rt-critical`. Put `n` frames of the active path into `work[.., ..got]`; returns
    /// `(got, starved)`. `got < n` only at the end of the stream.
    fn pull(&mut self, n: usize) -> (usize, usize) {
        let (ch, b) = (self.channels, self.block);
        let mut got = 0;
        while got < n {
            if self.bypass_active {
                if self.played < self.in_fill {
                    let k = (self.in_fill - self.played).min(n - got);
                    for c in 0..ch {
                        let src = c * b + self.played;
                        self.work[c * b + got..c * b + got + k]
                            .copy_from_slice(&self.input[src..src + k]);
                    }
                    self.played += k;
                    got += k;
                    continue;
                }
                if self.pad_left > 0 || self.in_fill == b {
                    self.push_input();
                    self.discard_output();
                    continue;
                }
                if self.source_ended {
                    self.ended = true;
                    break;
                }
                if self.fill_input() == 0 && !self.source_ended {
                    return self.starve(got, n);
                }
                continue;
            }
            match self.stretcher.available() {
                None => {
                    self.ended = true;
                    break;
                }
                Some(a) if a > 0 => {
                    let k = a.min(n - got);
                    if self.drop_left > 0 {
                        let k = k.min(self.drop_left);
                        let mut out = planes_mut(&mut self.spare, b, 0..k);
                        self.drop_left -= self.stretcher.retrieve(&mut out[..ch]).max(1);
                    } else {
                        let mut out = planes_mut(&mut self.work, b, got..got + k);
                        got += self.stretcher.retrieve(&mut out[..ch]).max(1);
                    }
                }
                Some(_) if self.input_done => {
                    self.ended = true;
                    break;
                }
                Some(_) => {
                    if self.pad_left == 0 && self.in_fill < b && !self.source_ended {
                        self.fill_input();
                        if self.in_fill < b && !self.source_ended {
                            return self.starve(got, n);
                        }
                    }
                    self.push_input();
                }
            }
        }
        (got, 0)
    }

    /// Silence for the rest of the block while the source is not ready.
    fn starve(&mut self, got: usize, n: usize) -> (usize, usize) {
        for plane in self.work.chunks_mut(self.block).take(self.channels) {
            plane[got..n].fill(0.0);
        }
        (n, n - got)
    }

    /// Read from the source until `input` holds a whole block, the source is not ready, or
    /// it ends. Returns the frames added.
    fn fill_input(&mut self) -> usize {
        let (ch, b) = (self.channels, self.block);
        let start = self.in_fill;
        while self.in_fill < b {
            let want = b - self.in_fill;
            match self.source.read(&mut self.read_buf[..want * ch]) {
                SourceRead::Frames(k) if k > 0 => {
                    let k = k.min(want);
                    for (i, frame) in self.read_buf[..k * ch].chunks_exact(ch).enumerate() {
                        for (c, &x) in frame.iter().enumerate() {
                            self.input[c * b + self.in_fill + i] = x;
                        }
                    }
                    self.in_fill += k;
                }
                SourceRead::End => {
                    self.source_ended = true;
                    break;
                }
                SourceRead::Frames(_) | SourceRead::NotReady => break,
            }
        }
        self.in_fill - start
    }

    /// Feed the stretcher one block: start-pad silence first, then the staged input (with
    /// `last` once the source has ended). One engine call of at most `max_block` frames.
    fn push_input(&mut self) {
        let ch = self.channels;
        if self.pad_left > 0 {
            let k = self.pad_left.min(self.block);
            let z = [&self.zeros[..k]; MAX_CHANNELS];
            let used = self.stretcher.process(&z[..ch], false);
            self.pad_left = if used == 0 { 0 } else { self.pad_left - used };
            return;
        }
        let last = self.source_ended;
        let input = planes(&self.input, self.block, 0..self.in_fill);
        self.stretcher.process(&input[..ch], last);
        self.input_done = last;
        self.in_fill = 0;
        self.played = 0;
    }

    /// Retrieve and drop everything the stretcher has ready.
    fn discard_output(&mut self) {
        let (ch, b) = (self.channels, self.block);
        while self.stretcher.available().is_some_and(|a| a > 0) {
            let mut out = planes_mut(&mut self.spare, b, 0..b);
            if self.stretcher.retrieve(&mut out[..ch]) == 0 {
                break;
            }
        }
    }
}
