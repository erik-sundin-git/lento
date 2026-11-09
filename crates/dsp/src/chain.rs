// SPDX-License-Identifier: GPL-3.0-or-later
//! The processing chain (SPEC-DSP-001, MVP stages):
//!
//! ```text
//! Source ─▶ history ─▶ [v1 channel matrix] ─▶ Stretcher ─▶ [v1 EQ] ─▶ [count-in] ─▶ volume ─▶ limiter ─▶ out
//! ```
//!
//! One [`Chain`] serves live playback and offline render (`SPEC-EXP-001`). It pulls
//! interleaved audio from a [`Source`] into a preallocated **history** ring
//! ([`HISTORY_FRAMES`]) and fills interleaved output blocks of any size.
//!
//! **Lanes.** Audio is produced by *lanes* that read the history: the stretch lane (the
//! current engine), a second engine lane used during a swap, and a dry lane (bypass,
//! 1:1). Each lane stamps every output frame with the source frame it plays, so the chain
//! knows [`Chain::source_position`]. A lane is *primed* at a source position `X` from the
//! history: it is fed the engine's start pad plus as much again of real audio before `X`,
//! drops the engine's start delay, then discards output until its clock reaches `X`. Its
//! first audible frame therefore plays source frame `X`.
//!
//! **Neutral settings** (100%, 0 c) play through the dry lane too, so they are
//! transparent (SPEC-PLAY-021 AC1); moving to or from them is a switch like bypass.
//!
//! **Switches** (quality swap, bypass or neutral on or off) prime the incoming lane at the outgoing
//! lane's position and run both for an equal-power crossfade of [`CROSSFADE_MS`]; the
//! playhead does not jump (SPEC-PLAY-040 AC1, SPEC-PLAY-041). Leaving bypass re-primes the
//! engine at the dry lane's position, so nothing bypass played is replayed. Requested
//! before the first output frame, a switch applies at once (a render can start bypassed).
//!
//! **Block-size independence.** Lanes feed their engine whole
//! [`StretchConfig::max_block`](crate::stretch::StretchConfig::max_block) blocks only when it
//! runs dry, the source is read in block-aligned requests, ramps and crossfades count
//! frames, switches start at the frame they were requested, and a source underrun inserts
//! exactly one block of silence. With the same calls at the same output frames, the
//! output is identical for every block size.
//!
//! **Live speed and pitch.** When [`Stretcher::live_changes_rt_safe`] is true, the chain
//! passes changes to the engine at once. When it is false (Rubber Band R2), the chain only
//! stores the new values and never calls into the engine from `process`;
//! [`Chain::stretch_change_pending`] reports it, and the owner builds and warms a new
//! instance with [`Chain::speed`]/[`Chain::pitch`] off-thread and swaps it in.
//!
//! **Position accuracy.** A lane's clock advances by its speed per output frame. A speed
//! change is assumed to reach the output at the source frame half a start pad behind the
//! engine's input; during speed changes the reported position can be off by up to about
//! one engine latency × the speed change, and it does not accumulate.
//!
//! Offline (studied) engines: priming feeds no pad, so swaps and leaving bypass mid-render
//! are not supported in [`ProcessMode::Offline`].

use crate::limiter::Limiter;
use crate::ramp::Ramp;
use crate::stretch::{MAX_CHANNELS, ProcessMode, Stretcher};
use slowdown_types::{Pitch, Speed};
use std::f64::consts::{FRAC_PI_2, PI};

/// Volume changes glide over this many ms (SPEC-PLAY-050 AC2, SPEC-DSP-002).
pub const VOLUME_RAMP_MS: f64 = 20.0;
/// Length of the equal-power crossfade for quality swaps and bypass, in ms.
pub const CROSSFADE_MS: f64 = 15.0;
/// Source frames kept in the history ring: far more than an engine's start pad, its
/// priming context, a block and the in-flight input at the lowest speed together.
pub const HISTORY_FRAMES: usize = 1 << 16;
/// Retired stretchers the chain can hold until [`Chain::take_retired`].
pub const RETIRE_SLOTS: usize = 4;
/// Pending speed changes a lane's clock tracks.
const MAX_EVENTS: usize = 32;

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

/// Why [`Chain::swap_stretcher`] did not take an instance.
#[derive(Debug)]
pub enum SwapError<S> {
    /// Its sample rate, channel count or block size differs. The instance was put in the
    /// retire queue ([`Chain::take_retired`]).
    Mismatch,
    /// The retire queue has no room for the instances this swap would retire. The
    /// instance is handed back: send it off the real-time thread, never drop it there.
    RetireFull(S),
}

/// Which lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Which {
    Stretch,
    Other,
    Dry,
}

#[derive(Clone, Copy, Debug)]
struct Xfade {
    from: Which,
    to: Which,
    at: usize,
}

/// What a lane could produce.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fill {
    Ready,
    Starved,
    Ended,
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

fn ms_to_frames(ms: f64, sample_rate: u32) -> usize {
    (ms * f64::from(sample_rate) / 1000.0).round() as usize
}

/// The last [`HISTORY_FRAMES`] source frames, planar, indexed by absolute source frame.
#[derive(Debug)]
struct History {
    buf: Vec<f32>,
    read_buf: Vec<f32>,
    channels: usize,
    block: usize,
    /// One past the newest frame read.
    end: i64,
    source_ended: bool,
}

impl History {
    /// `rt-critical`. Read from `src` until frame `upto` is in, in block-aligned requests.
    /// Non-finite samples become 0. Stops early at `NotReady` or the end.
    fn ensure<Src: Source>(&mut self, src: &mut Src, upto: i64) {
        let (ch, b) = (self.channels, self.block);
        while self.end < upto && !self.source_ended {
            let want = b - (self.end as usize % b);
            match src.read(&mut self.read_buf[..want * ch]) {
                SourceRead::Frames(k) if k > 0 => {
                    let k = k.min(want);
                    for (i, frame) in self.read_buf[..k * ch].chunks_exact(ch).enumerate() {
                        let slot = (self.end as usize + i) % HISTORY_FRAMES;
                        for (c, &x) in frame.iter().enumerate() {
                            self.buf[c * HISTORY_FRAMES + slot] =
                                if x.is_finite() { x } else { 0.0 };
                        }
                    }
                    self.end += k as i64;
                }
                SourceRead::End => self.source_ended = true,
                SourceRead::Frames(_) | SourceRead::NotReady => return,
            }
        }
    }

    /// Sample of channel `c` at source frame `f`; 0 outside what the ring holds.
    fn get(&self, c: usize, f: i64) -> f32 {
        if f < 0 || f >= self.end || f < self.end - HISTORY_FRAMES as i64 {
            return 0.0;
        }
        self.buf[c * HISTORY_FRAMES + f as usize % HISTORY_FRAMES]
    }
}

/// A lane's source clock: the source frame of its next output frame.
#[derive(Clone, Copy, Debug)]
struct Clock {
    pos: f64,
    speed: f64,
    /// Speed after all pending events.
    last: f64,
    /// Pending changes: (source frame where it reaches the output, new speed).
    events: [(f64, f64); MAX_EVENTS],
    head: usize,
    len: usize,
}

impl Clock {
    fn new() -> Self {
        Self {
            pos: 0.0,
            speed: 1.0,
            last: 1.0,
            events: [(0.0, 1.0); MAX_EVENTS],
            head: 0,
            len: 0,
        }
    }

    fn reset(&mut self, pos: f64, speed: f64) {
        (self.pos, self.speed, self.last, self.len) = (pos, speed, speed, 0);
    }

    /// The position of this output frame; advances one frame.
    fn step(&mut self) -> f64 {
        while self.len > 0 && self.pos >= self.events[self.head].0 {
            self.speed = self.events[self.head].1;
            self.head = (self.head + 1) % MAX_EVENTS;
            self.len -= 1;
        }
        let p = self.pos;
        self.pos += self.speed;
        p
    }

    fn push(&mut self, at: f64, speed: f64) {
        if speed == self.last {
            return;
        }
        if self.len == MAX_EVENTS {
            self.speed = self.events[self.head].1;
            self.head = (self.head + 1) % MAX_EVENTS;
            self.len -= 1;
        }
        self.events[(self.head + self.len) % MAX_EVENTS] = (at, speed);
        self.len += 1;
        self.last = speed;
    }
}

/// One audio path over the history: an engine (`s`), or the dry path (`s == None`).
#[derive(Debug)]
struct Lane<S> {
    s: Option<S>,
    channels: usize,
    block: usize,
    /// Produced, not yet output: planar audio and the source frame of each frame.
    buf: Vec<f32>,
    pos_buf: Vec<f64>,
    len: usize,
    /// Next source frame to feed the engine (negative: silence before the song).
    in_pos: i64,
    pad: usize,
    drop_left: usize,
    target: f64,
    clock: Clock,
    input_done: bool,
    /// The engine has been fed nothing since it was installed (warmed and reset).
    fresh: bool,
    /// Re-priming a used engine: (old input end, new input start). Its stale in-flight
    /// output plays out until the clock reaches the old end; the clock then continues
    /// from the new start.
    junction: Option<(f64, f64)>,
}

impl<S: Stretcher> Lane<S> {
    fn new(s: Option<S>, channels: usize, block: usize) -> Self {
        Self {
            s,
            channels,
            block,
            buf: vec![0.0; channels * block],
            pos_buf: vec![0.0; block],
            len: 0,
            in_pos: 0,
            pad: 0,
            drop_left: 0,
            target: 0.0,
            clock: Clock::new(),
            input_done: false,
            fresh: true,
            junction: None,
        }
    }

    /// Install a fresh (warmed, reset) engine; returns the previous one.
    fn install(&mut self, s: S) -> Option<S> {
        self.fresh = true;
        self.junction = None;
        self.s.replace(s)
    }

    fn warming(&self) -> bool {
        self.drop_left > 0 || self.junction.is_some() || self.clock.pos < self.target
    }

    /// Source frame of the next frame this lane outputs.
    fn next_pos(&self) -> f64 {
        if self.len > 0 {
            self.pos_buf[0]
        } else if self.s.is_some() && self.warming() {
            self.target
        } else {
            self.clock.pos
        }
    }

    /// `rt-critical`. Start playing at source frame `x` (see the module docs).
    fn prime(&mut self, x: f64, spare: &mut [f32]) {
        let (ch, b) = (self.channels, self.block);
        let x = x.round();
        self.len = 0;
        let Some(s) = self.s.as_mut() else {
            self.clock.reset(x, 1.0);
            return;
        };
        // Stale output still in the engine: drop it, keeping the clock in step.
        while let Some(a) = s.available().filter(|&a| a > 0) {
            let mut out = planes_mut(spare, b, 0..a.min(b));
            let got = s.retrieve(&mut out[..ch]);
            if got == 0 {
                break;
            }
            if !self.fresh && self.drop_left == 0 {
                for _ in 0..got {
                    self.clock.step();
                }
            }
        }
        let (pad, delay) = match s.config().mode {
            ProcessMode::RealTime => {
                let lat = s.latency();
                (lat.start_pad, lat.start_delay)
            }
            ProcessMode::Offline => (0, 0),
        };
        // Real audio before `X` flushes whatever an earlier stretch left in the engine (no
        // `reset` on the RT thread); 2 × pad removed every artifact in the switch tests.
        let warm = 2 * pad;
        let start = x as i64 - (pad + warm) as i64;
        self.pad = pad;
        self.target = x;
        if self.fresh || self.drop_left > 0 {
            // A fresh engine: the start pad's output is the start delay (ADR 0001 §5).
            self.drop_left = delay;
            self.junction = None;
            self.clock.reset((start + pad as i64) as f64, s.speed());
        } else {
            // A used engine in steady state: its in-flight input plays out first.
            self.junction = Some((self.in_pos as f64, start as f64));
        }
        self.in_pos = start;
        self.input_done = false;
    }

    /// `rt-critical`. Drop the first `k` buffered frames.
    fn consume(&mut self, k: usize) {
        let (b, len) = (self.block, self.len);
        let k = k.min(len);
        if k == 0 {
            return;
        }
        for plane in self.buf.chunks_mut(b) {
            plane.copy_within(k..len, 0);
        }
        self.pos_buf.copy_within(k..len, 0);
        self.len -= k;
    }

    /// `rt-critical`. Produce until `n` (≤ block) frames are buffered.
    fn fill<Src: Source>(
        &mut self,
        n: usize,
        hist: &mut History,
        src: &mut Src,
        feed: &mut [f32],
        spare: &mut [f32],
    ) -> Fill {
        let (ch, b) = (self.channels, self.block);
        let Some(s) = self.s.as_mut() else {
            return self.fill_dry(n, hist, src);
        };
        while self.len < n {
            let Some(a) = s.available() else {
                return Fill::Ended;
            };
            if a > 0 {
                let warming =
                    self.drop_left > 0 || self.junction.is_some() || self.clock.pos < self.target;
                let k = if !warming {
                    a.min(b - self.len)
                } else if self.drop_left > 0 {
                    a.min(b).min(self.drop_left)
                } else {
                    let to = self.junction.map_or(self.target, |(end, _)| end);
                    let frames = (to - self.clock.pos) / self.clock.speed;
                    a.min(b).min(frames.ceil().max(1.0) as usize)
                };
                let got = if warming {
                    let mut out = planes_mut(spare, b, 0..k);
                    s.retrieve(&mut out[..ch])
                } else {
                    let mut out = planes_mut(&mut self.buf, b, self.len..self.len + k);
                    s.retrieve(&mut out[..ch])
                };
                // An engine that reports output but delivers none: an underrun, never a
                // stale frame (review M1-06 #5).
                if got == 0 {
                    return Fill::Starved;
                }
                if self.drop_left > 0 {
                    self.drop_left -= got.min(self.drop_left);
                } else if warming {
                    for _ in 0..got {
                        self.clock.step();
                        if let Some((end, start)) = self.junction {
                            if self.clock.pos >= end {
                                self.clock.pos = start + (self.clock.pos - end);
                                self.junction = None;
                            }
                        }
                    }
                } else {
                    for i in 0..got {
                        self.pos_buf[self.len + i] = self.clock.step();
                    }
                    self.len += got;
                }
                continue;
            }
            if self.input_done {
                return Fill::Ended;
            }
            let need = self.in_pos + b as i64;
            hist.ensure(src, need);
            let end = need.min(hist.end);
            if end < need && !hist.source_ended {
                return Fill::Starved;
            }
            let k = (end - self.in_pos).max(0) as usize;
            for (c, plane) in feed.chunks_mut(b).take(ch).enumerate() {
                for (i, x) in plane[..k].iter_mut().enumerate() {
                    *x = hist.get(c, self.in_pos + i as i64);
                }
            }
            let last = hist.source_ended && end >= hist.end;
            let input = planes(feed, b, 0..k);
            s.process(&input[..ch], last);
            self.fresh = false;
            self.in_pos += k as i64;
            self.input_done = last;
        }
        Fill::Ready
    }

    fn fill_dry<Src: Source>(&mut self, n: usize, hist: &mut History, src: &mut Src) -> Fill {
        let b = self.block;
        while self.len < n {
            let p = self.clock.pos as i64;
            if p >= hist.end {
                hist.ensure(src, p + b as i64);
                if p >= hist.end {
                    return if hist.source_ended {
                        Fill::Ended
                    } else {
                        Fill::Starved
                    };
                }
            }
            let k = (n - self.len).min((hist.end - p) as usize);
            for (c, plane) in self.buf.chunks_mut(b).enumerate() {
                for (i, x) in plane[self.len..self.len + k].iter_mut().enumerate() {
                    *x = hist.get(c, p + i as i64);
                }
            }
            for (i, slot) in self.pos_buf[self.len..self.len + k].iter_mut().enumerate() {
                *slot = (p + i as i64) as f64;
            }
            self.clock.pos += k as f64;
            self.len += k;
        }
        Fill::Ready
    }
}

/// The MVP processing chain. See the module docs.
#[derive(Debug)]
pub struct Chain<Src, S> {
    source: Src,
    hist: History,
    channels: usize,
    block: usize,
    /// Planar scratch: engine input, discarded engine output, mixed output.
    feed: Vec<f32>,
    spare: Vec<f32>,
    work: Vec<f32>,
    stretch: Lane<S>,
    other: Lane<S>,
    dry: Lane<S>,
    /// The dry lane is the audible one (bypass applied).
    dry_active: bool,
    xfade: Option<Xfade>,
    xfade_len: usize,
    /// Requested bypass.
    bypass: bool,
    pending: Option<S>,
    retired: [Option<S>; RETIRE_SLOTS],
    speed: Speed,
    pitch: Pitch,
    volume_db: f32,
    volume: Ramp,
    volume_len: u32,
    started: bool,
    /// Silence still to emit for a source underrun.
    gap_left: usize,
    ended: bool,
    /// Silent frames still to push through the limiter after the stream ended.
    tail_left: usize,
    finished: bool,
    limiter: Limiter,
    gain_reduction_db: f32,
}

impl<Src: Source, S: Stretcher> Chain<Src, S> {
    /// Build a chain at speed 100%, no pitch shift, 0 dB, not bypassed, limiter on. The
    /// channel count, rate and block size come from `stretcher.config()`; `stretcher` must
    /// already be warmed up ([`crate::stretch::warm_up`]) for real-time use. Allocates:
    /// call it off the real-time thread.
    pub fn new(source: Src, stretcher: S) -> Self {
        let cfg = stretcher.config();
        let (ch, b) = (cfg.channels, cfg.max_block);
        let limiter = Limiter::new(cfg.sample_rate, ch);
        let mut chain = Self {
            source,
            hist: History {
                buf: vec![0.0; ch * HISTORY_FRAMES],
                read_buf: vec![0.0; ch * b],
                channels: ch,
                block: b,
                end: 0,
                source_ended: false,
            },
            channels: ch,
            block: b,
            feed: vec![0.0; ch * b],
            spare: vec![0.0; ch * b],
            work: vec![0.0; ch * b],
            stretch: Lane::new(Some(stretcher), ch, b),
            other: Lane::new(None, ch, b),
            dry: Lane::new(None, ch, b),
            dry_active: false,
            xfade: None,
            xfade_len: ms_to_frames(CROSSFADE_MS, cfg.sample_rate).max(1),
            bypass: false,
            pending: None,
            retired: [const { None }; RETIRE_SLOTS],
            speed: Speed::NORMAL,
            pitch: Pitch::ZERO,
            volume_db: 0.0,
            volume: Ramp::new(1.0),
            volume_len: ms_to_frames(VOLUME_RAMP_MS, cfg.sample_rate) as u32,
            started: false,
            gap_left: 0,
            ended: false,
            tail_left: limiter.latency(),
            finished: false,
            limiter,
            gain_reduction_db: 0.0,
        };
        chain.apply_stretch_params();
        chain.stretch.prime(0.0, &mut chain.spare);
        chain.dry.prime(0.0, &mut chain.spare);
        chain
    }

    /// `rt-critical`. Fill `out` (interleaved; a trailing partial frame is left untouched)
    /// and report what was written. Never allocates, locks or blocks.
    pub fn process(&mut self, out: &mut [f32]) -> Rendered {
        let total = out.len() / self.channels;
        let mut r = Rendered::default();
        while r.frames < total && !self.finished {
            let mut n = (total - r.frames).min(self.block);
            if self.gap_left > 0 || self.ended {
                let left = if self.ended {
                    self.tail_left
                } else {
                    self.gap_left
                };
                let k = n.min(left);
                for plane in self.work.chunks_mut(self.block) {
                    plane[..k].fill(0.0);
                }
                if self.ended {
                    self.tail_left -= k;
                    self.finished = self.tail_left == 0;
                } else {
                    self.gap_left -= k;
                    r.starved += k;
                }
                self.post(out, r.frames, k);
                r.frames += k;
                continue;
            }
            if self.xfade.is_none() {
                self.apply_switches();
            }
            if let Some(x) = self.xfade {
                n = n.min(self.xfade_len - x.at);
            }
            let (from, to) = match self.xfade {
                Some(x) => (x.from, Some(x.to)),
                None => (self.audible(), None),
            };
            let mut k = n;
            let (mut starve, mut end) = (false, false);
            let fa = self.fill_lane(from, n);
            let la = self.lane(from).len;
            match fa {
                Fill::Starved => (k, starve) = (k.min(la), true),
                // An outgoing lane that ended just fades out over silence.
                Fill::Ended if to.is_none() => (k, end) = (k.min(la), true),
                _ => {}
            }
            if let Some(w) = to {
                let fb = self.fill_lane(w, n);
                let lb = self.lane(w).len;
                match fb {
                    Fill::Starved => (k, starve) = (k.min(lb), true),
                    Fill::Ended => (k, end) = (k.min(lb), true),
                    Fill::Ready => {}
                }
            }
            self.mix(from, to, k);
            self.lane_mut(from).consume(k);
            if let Some(w) = to {
                self.lane_mut(w).consume(k);
            }
            if let Some(x) = self.xfade.as_mut() {
                x.at += k;
                if x.at >= self.xfade_len {
                    self.finish_xfade();
                }
            }
            self.post(out, r.frames, k);
            r.frames += k;
            self.started |= k > 0;
            if k < n {
                if end {
                    self.ended = true;
                } else if starve {
                    self.gap_left = self.block;
                }
            }
        }
        self.gain_reduction_db = self.limiter.take_gain_reduction_db();
        r.ended = self.finished;
        r
    }

    /// The source frame (fractional at non-unity speed) that the next output frame plays,
    /// before the limiter's [`Chain::latency_frames`] of output delay: the playhead for
    /// position reporting (SPEC-PLAY-012). Holds still during underruns.
    pub fn source_position(&self) -> f64 {
        let w = self.xfade.map_or(self.audible(), |x| x.to);
        self.lane(w).next_pos()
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
    /// stretch or pitch; volume and the limiter still apply) from the current playhead,
    /// through an aligned crossfade. Speed and pitch stay stored. `rt-critical`.
    pub fn set_bypass(&mut self, on: bool) {
        self.bypass = on;
    }

    /// Switch the output limiter on (the default) or off; off, samples are hard-clamped to
    /// ±1.0 instead (SPEC-DSP-030 AC5, SPEC-DSP-031). `rt-critical`.
    pub fn set_limiter(&mut self, on: bool) {
        self.limiter.set_enabled(on);
    }

    /// Hand over a warmed-up stretcher (new quality, or new speed/pitch for an engine
    /// without real-time-safe live changes). It is primed from the history at the
    /// playhead and crossfaded in without moving it (SPEC-PLAY-040 AC1); if the chain is
    /// bypassed it simply replaces the idle engine. It gets the chain's speed and pitch if
    /// its live changes are real-time safe. A newer swap replaces one not started yet.
    /// Every instance the chain lets go waits in [`Chain::take_retired`]. `rt-critical`.
    ///
    /// # Errors
    /// [`SwapError::Mismatch`] (instance retired) if its rate, channels or block size
    /// differ; [`SwapError::RetireFull`] (instance handed back) if the retire queue lacks
    /// room for what the swap will retire.
    #[must_use = "a rejected stretcher may be handed back and must not be dropped on the RT thread"]
    pub fn swap_stretcher(&mut self, new: S) -> Result<(), SwapError<S>> {
        let free = self.retired.iter().filter(|r| r.is_none()).count();
        let (a, b) = (self.stretcher().config(), new.config());
        if (a.sample_rate, a.channels, a.max_block) != (b.sample_rate, b.channels, b.max_block) {
            if free == 0 {
                return Err(SwapError::RetireFull(new));
            }
            self.retire(new);
            return Err(SwapError::Mismatch);
        }
        let swapping = self.xfade.is_some_and(|x| x.to == Which::Other);
        let needed = 1 + usize::from(self.pending.is_some()) + usize::from(swapping);
        if free < needed {
            return Err(SwapError::RetireFull(new));
        }
        if let Some(old) = self.pending.replace(new) {
            self.retire(old);
        }
        Ok(())
    }

    /// A stretcher the chain has let go of. Take them all and drop them off the real-time
    /// thread (dropping frees memory). `rt-critical`.
    pub fn take_retired(&mut self) -> Option<S> {
        self.retired.iter_mut().find_map(Option::take)
    }

    /// True when the stored speed or pitch differs from the engine's and the engine cannot
    /// change live: swap in a new instance built with [`Chain::speed`] and [`Chain::pitch`].
    pub fn stretch_change_pending(&self) -> bool {
        let s = self.stretcher();
        !s.live_changes_rt_safe()
            && ((s.speed() - self.speed.ratio()).abs() > 1e-9
                || (s.pitch_cents() - f64::from(self.pitch.total_cents())).abs() > 1e-9)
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

    /// Whether the limiter is on.
    pub fn limiter(&self) -> bool {
        self.limiter.enabled()
    }

    /// The highest limiter gain reduction during the last [`Chain::process`] call, in dB
    /// (SPEC-DSP-030 AC4; compare with [`crate::limiter::CLIP_INDICATOR_DB`]).
    pub fn gain_reduction_db(&self) -> f32 {
        self.gain_reduction_db
    }

    /// Output delay of the chain in frames after [`Chain::source_position`]: the limiter
    /// look-ahead (SPEC-DSP-030 AC3). Position reporting adds it (SPEC-PLAY-012).
    pub fn latency_frames(&self) -> usize {
        self.limiter.latency()
    }

    /// The current stretcher.
    pub fn stretcher(&self) -> &S {
        self.stretch
            .s
            .as_ref()
            .expect("the stretch lane always has an engine")
    }

    /// The current stretcher, e.g. to [`Stretcher::study`] the input before an offline
    /// render.
    pub fn stretcher_mut(&mut self) -> &mut S {
        self.stretch
            .s
            .as_mut()
            .expect("the stretch lane always has an engine")
    }

    /// The source, e.g. for the transport to seek.
    pub fn source_mut(&mut self) -> &mut Src {
        &mut self.source
    }

    /// Bypass, or neutral settings: engines are not transparent at 100% and 0 c (R3 nulls
    /// at about −37 dBFS), so the dry lane plays them (SPEC-PLAY-021 AC1).
    fn wants_dry(&self) -> bool {
        self.bypass || (self.speed == Speed::NORMAL && self.pitch == Pitch::ZERO)
    }

    fn audible(&self) -> Which {
        if self.dry_active {
            Which::Dry
        } else {
            Which::Stretch
        }
    }

    fn lane(&self, w: Which) -> &Lane<S> {
        match w {
            Which::Stretch => &self.stretch,
            Which::Other => &self.other,
            Which::Dry => &self.dry,
        }
    }

    fn lane_mut(&mut self, w: Which) -> &mut Lane<S> {
        match w {
            Which::Stretch => &mut self.stretch,
            Which::Other => &mut self.other,
            Which::Dry => &mut self.dry,
        }
    }

    fn fill_lane(&mut self, w: Which, n: usize) -> Fill {
        let lane = match w {
            Which::Stretch => &mut self.stretch,
            Which::Other => &mut self.other,
            Which::Dry => &mut self.dry,
        };
        lane.fill(
            n,
            &mut self.hist,
            &mut self.source,
            &mut self.feed,
            &mut self.spare,
        )
    }

    /// Put an instance in the first free retire slot. Callers reserve the room first; if
    /// there were none, dropping here is the lesser evil.
    fn retire(&mut self, s: S) {
        if let Some(slot) = self.retired.iter_mut().find(|r| r.is_none()) {
            *slot = Some(s);
        }
    }

    fn apply_stretch_params(&mut self) {
        let (speed, cents) = (self.speed.ratio(), f64::from(self.pitch.total_cents()));
        for lane in [&mut self.stretch, &mut self.other] {
            if let Some(s) = lane.s.as_mut().filter(|s| s.live_changes_rt_safe()) {
                s.set_speed(speed);
                s.set_pitch_cents(cents);
                let at = lane.in_pos as f64 - lane.pad as f64 / 2.0;
                lane.clock.push(at, s.speed());
            }
        }
    }

    /// Start a pending switch, if any; called at a chunk start with no crossfade running.
    fn apply_switches(&mut self) {
        let first = !self.started;
        if let Some(new) = self.pending.take() {
            if first || self.dry_active {
                if let Some(old) = self.stretch.install(new) {
                    self.retire(old);
                }
                self.apply_stretch_params();
                if !self.dry_active {
                    self.stretch.prime(0.0, &mut self.spare);
                }
            } else {
                let x = self.stretch.next_pos();
                self.other.install(new);
                self.apply_stretch_params();
                self.other.prime(x, &mut self.spare);
                self.start_xfade(Which::Stretch, Which::Other);
            }
            return;
        }
        let want_dry = self.wants_dry();
        if want_dry == self.dry_active {
            return;
        }
        if first {
            self.dry_active = want_dry;
            return;
        }
        if want_dry {
            let x = self.stretch.next_pos();
            self.dry.prime(x, &mut self.spare);
            self.start_xfade(Which::Stretch, Which::Dry);
        } else {
            let x = self.dry.next_pos();
            self.stretch.prime(x, &mut self.spare);
            self.start_xfade(Which::Dry, Which::Stretch);
        }
    }

    fn start_xfade(&mut self, from: Which, to: Which) {
        self.xfade = Some(Xfade { from, to, at: 0 });
    }

    fn finish_xfade(&mut self) {
        let Some(x) = self.xfade.take() else {
            return;
        };
        match x.to {
            Which::Other => {
                std::mem::swap(&mut self.stretch, &mut self.other);
                self.other.len = 0;
                if let Some(old) = self.other.s.take() {
                    self.retire(old);
                }
            }
            Which::Dry => self.dry_active = true,
            Which::Stretch => self.dry_active = false,
        }
    }

    /// `rt-critical`. Mix `k` frames of the audible lane(s) into `work`: during a
    /// crossfade, equal-power (cos/sin) from `from` to `to`. Frames past a lane's buffer
    /// (an ended lane) count as silence.
    fn mix(&mut self, from: Which, to: Option<Which>, k: usize) {
        let b = self.block;
        let at = self.xfade.map_or(0, |x| x.at);
        let len = self.xfade_len as f64;
        let (stretch, other, dry) = (&self.stretch, &self.other, &self.dry);
        let get = |w: Which| match w {
            Which::Stretch => stretch,
            Which::Other => other,
            Which::Dry => dry,
        };
        let sample = |lane: &Lane<S>, c: usize, i: usize| {
            if i < lane.len {
                lane.buf[c * b + i]
            } else {
                0.0
            }
        };
        let a = get(from);
        for c in 0..self.channels {
            for i in 0..k {
                let xa = sample(a, c, i);
                self.work[c * b + i] = match to {
                    None => xa,
                    Some(w) => {
                        let xb = sample(get(w), c, i);
                        // Equal power (cos² + sin² = 1) along a raised-cosine curve, so
                        // neither gain starts or ends with a kink.
                        let t = (at + i) as f64 / len;
                        let theta = FRAC_PI_2 * (0.5 - 0.5 * (PI * t).cos());
                        (f64::from(xa) * theta.cos() + f64::from(xb) * theta.sin()) as f32
                    }
                };
            }
        }
    }

    /// `rt-critical`. Volume and limiter for `k` frames of `work`, written to `out` at
    /// frame `at`.
    fn post(&mut self, out: &mut [f32], at: usize, k: usize) {
        let ch = self.channels;
        for i in 0..k {
            let g = self.volume.next();
            let frame = &mut out[(at + i) * ch..(at + i + 1) * ch];
            for (c, o) in frame.iter_mut().enumerate() {
                *o = self.work[c * self.block + i] * g;
            }
            self.limiter.process(frame);
        }
    }
}
