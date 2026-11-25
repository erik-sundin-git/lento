// SPDX-License-Identifier: GPL-3.0-or-later
//! The processing chain (SPEC-DSP-001, MVP stages):
//!
//! ```text
//! Source ─▶ history ─▶ [v1 channel matrix] ─▶ Stretcher ─▶ [v1 EQ] ─▶ gap/count-in ─▶ volume ─▶ limiter ─▶ out
//! ```
//!
//! One [`Chain`] serves live playback and offline render (`SPEC-EXP-001`). It pulls
//! interleaved audio from a [`Source`] into a preallocated **history** ring
//! ([`HISTORY_SECONDS`], at least [`HISTORY_FRAMES`]) and fills interleaved output blocks of any size.
//!
//! **Lanes.** Audio is produced by *lanes* that read the history: the stretch lane (the
//! current engine), a second engine lane used during a swap, and a dry lane (1:1). Each
//! lane stamps every output frame with the source frame it plays, so the chain knows
//! [`Chain::source_position`]. An engine lane is *primed* at a source position `X`: a
//! fresh engine gets the start pad from the history just before `X` and drops the start
//! delay (ADR 0001 §5); a used one plays out its in-flight input, then gets 3 × pad of
//! history before `X`. Either way its output is then discarded until its clock reaches
//! `X`, so its first audible frame plays source frame `X`.
//!
//! **Real-time budget.** Priming is background work: it runs on a grid of one
//! `max_block` of output, with a bounded credit of engine frames (input fed plus output
//! retrieved) per cell, about half the steady-state work, while the outgoing lane keeps
//! playing. A swap is scheduled for the grid cell where the estimated priming is done,
//! and the incoming lane is primed toward the playhead predicted for that moment. The
//! crossfade starts only once it is primed and aligned with the outgoing lane.
//!
//! **Dry lane.** Bypass and neutral settings play the dry lane: engines are not
//! transparent at 100% and 0 c, so neutral settings (held for [`NEUTRAL_HOLD_MS`]) switch
//! to dry to meet SPEC-PLAY-021 AC1. While dry is audible, an engine with real-time-safe
//! live changes keeps *following* it at 1.0× (within a budget), so leaving dry needs no
//! priming: the switch back is immediate (SPEC-PLAY-020 AC3). Other engines are re-primed
//! in the background first.
//!
//! **Switches** (quality swap, dry on or off) run a raised-cosine crossfade of
//! [`CROSSFADE_MS`] between aligned lanes: the playhead does not jump (SPEC-PLAY-040
//! AC1, SPEC-PLAY-041) and nothing is replayed. Its gains are equal-gain for coherent
//! lanes and compensated for the lanes' measured correlation otherwise (an engine's
//! phase drifts against the dry signal after speed changes), so the level neither
//! swells nor dips. Requested
//! before the first output frame, a switch applies at once (a render can start bypassed).
//!
//! **Block-size independence.** Engines get whole
//! [`StretchConfig::max_block`](crate::stretch::StretchConfig::max_block) blocks, the
//! source is read in block-aligned requests, background work and switch decisions happen
//! on the output grid, ramps and crossfades count frames, and a source underrun inserts
//! exactly one block of silence. With the same calls at the same output frames, the
//! output is identical for every block size. A request takes effect at the next grid
//! point (≤ one block later).
//!
//! **Live speed and pitch.** When [`Stretcher::live_changes_rt_safe`] is true, the chain
//! passes changes to the engine at once. When it is false (Rubber Band R2), the chain only
//! stores them and never calls into the engine from `process`;
//! [`Chain::stretch_change_pending`] reports it, and the owner builds and warms a new
//! instance with [`Chain::speed`]/[`Chain::pitch`] off-thread and swaps it in.
//!
//! **Position accuracy.** A lane's clock advances by its speed per output frame. A speed
//! change is assumed to reach the output at the source frame one start pad behind the
//! engine's input; during speed changes the reported position can be off by up to about
//! one engine latency × the speed change, and it does not accumulate.
//!
//! **History.** Everything a lane may still read (the outgoing lane's input, a priming
//! lane's context and its predicted target) must fit in the ring; a `debug_assert!`
//! checks every read. Priming targets lie furthest ahead when a non-real-time-safe engine
//! is re-primed at low speed while dry plays (about 0.8 s at 20%); 192 kHz is covered by
//! a test.
//!
//! Offline (studied) engines: priming feeds no pad, so swaps and leaving the dry lane
//! mid-render are not supported in [`ProcessMode::Offline`].
//!
//! **Channel matrix** (SPEC-PLAY-051/052, before the stretcher). It is applied to the
//! source as it enters the history, so every lane hears the same matrixed audio; new
//! settings apply at the next grid point to frames read after it. When the target sends
//! one signal to both ears, [`Chain::stretch_channels_pending`] asks for a one-channel
//! engine (SPEC-PLAY-052 AC3): swapped in like any other, it is fed the channel mean
//! (exact once [`Matrix::mono_now`]) and its output goes to every channel. While such an
//! engine is audible, a stereo target is held back until a full-channel engine has been
//! swapped in, so the output never collapses to a mono mix; a one-channel engine still
//! priming when a stereo target arrives is dropped (retired). A one-channel engine is
//! crossfaded in only when the frames around the crossfade (one start pad back) all lie
//! at or after `mono_from`, the first history frame the settled matrix covers: frames
//! read before the change or during its ramp hold the channel mean, not the one signal.
//! Until then its priming retries one grid cell later, staying aligned.
//!
//! **EQ** (SPEC-DSP-010, after the stretcher, before the count-in): runs on the mixed
//! output of the lanes, on all channels (no stale state when the mono path ends);
//! [`Chain::reset_effects`] clears its state on a seek. Chain bypass also bypasses it
//! (SPEC-PLAY-041); flat, it is a bit-exact skip. During a gap's rest it is fed silence
//! so its tail decays; underrun and end silence skip it.

use crate::eq::{BANDS, Eq, Preset};
use crate::gap::{Gap, GapLen};
use crate::limiter::{CLIP_INDICATOR_DB, Limiter};
use crate::loop_reader::LOOP_XFADE_RANGE_MS;
use crate::matrix::{ChannelMode, Matrix};
use crate::ramp::Ramp;
use crate::stretch::{MAX_CHANNELS, ProcessMode, Stretcher};
use lento_types::{Pitch, Speed};
use std::f64::consts::PI;

/// Volume changes glide over this many ms (SPEC-PLAY-050 AC2, SPEC-DSP-002).
pub const VOLUME_RAMP_MS: f64 = 20.0;
/// Highest volume, in dB (SPEC-PLAY-050 AC1 [v1]; the limiter keeps it below the ceiling).
pub const MAX_VOLUME_DB: f32 = 12.0;
/// Length of the equal-gain crossfade for quality swaps and dry switches, in ms.
pub const CROSSFADE_MS: f64 = 15.0;
/// Speed and pitch must stay exactly neutral this long before the dry lane takes over.
/// Any non-neutral value leaves it at once.
pub const NEUTRAL_HOLD_MS: f64 = 250.0;
/// Seconds of source the history ring keeps, at the chain's sample rate.
pub const HISTORY_SECONDS: f64 = 2.0;
/// The history ring holds at least this many source frames.
pub const HISTORY_FRAMES: usize = 1 << 16;
/// Retired stretchers the chain can hold until [`Chain::take_retired`].
pub const RETIRE_SLOTS: usize = 4;
/// Pending speed changes a lane's clock tracks.
const MAX_EVENTS: usize = 32;
/// Background priming credit per grid cell, as a fraction of the steady-state engine
/// work `(1 + speed) × block`.
const PRIME_RATE: f64 = 0.5;
/// Background follow credit per grid cell, in blocks: 1.0× playback (input plus output)
/// plus room to catch up.
const FOLLOW_RATE: f64 = 2.5;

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

    /// `rt-critical`. The oldest loop wrap or start read and not yet taken, if any (the gap
    /// stage takes them). The default source never wraps; a wrapper must forward this, or
    /// gaps and count-ins are silently lost.
    fn take_seam(&mut self) -> Option<Seam> {
        None
    }
}

/// A loop wrap or loop start in stream frames (frames the source handed out since it was
/// created): the wrap crossfade starts at `at`; the next pass (A, or A − pre-roll) starts
/// at `resume`, and A itself at `a`. A loop start (`start`) has `at == resume`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Seam {
    pub at: u64,
    pub resume: u64,
    pub a: u64,
    pub start: bool,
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
    /// Correlation of the two lanes, measured when the crossfade starts.
    rho: Option<f64>,
}

/// The switch state machine.
#[derive(Clone, Copy, Debug)]
enum Phase {
    Steady,
    /// An engine lane is primed in the background; at output frame `at` it is finished,
    /// aligned and crossfaded in.
    Prep {
        lane: Which,
        at: u64,
    },
    Xfade(Xfade),
}

/// What a lane could produce.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fill {
    Ready,
    Starved,
    Ended,
}

/// Progress of background work on a lane.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Work {
    /// Aligned with the goal (or the engine has ended).
    Done,
    /// Out of credit.
    Pending,
    /// The source is not ready.
    Starved,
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

/// The lane `w` of (stretch, other, dry).
fn pick<'a, S>(w: Which, s: &'a Lane<S>, o: &'a Lane<S>, d: &'a Lane<S>) -> &'a Lane<S> {
    match w {
        Which::Stretch => s,
        Which::Other => o,
        Which::Dry => d,
    }
}

fn ms_to_frames(ms: f64, sample_rate: u32) -> usize {
    (ms * f64::from(sample_rate) / 1000.0).round() as usize
}

/// The last `cap` source frames, planar, indexed by absolute source frame.
#[derive(Debug)]
struct History {
    buf: Vec<f32>,
    cap: usize,
    read_buf: Vec<f32>,
    channels: usize,
    block: usize,
    /// One past the newest frame read.
    end: i64,
    source_ended: bool,
    /// The channel matrix, applied to frames as they are read (SPEC-DSP-001 stage 4).
    matrix: Matrix,
    /// The first frame of the current settled one-signal stretch ([`Matrix::mono_now`]
    /// for it and every frame read since); `i64::MAX` while the matrix is not there.
    /// Conservative by up to one read (block-aligned, so block-size independent).
    mono_from: i64,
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
                    let read = &mut self.read_buf[..k * ch];
                    for x in read.iter_mut().filter(|x| !x.is_finite()) {
                        *x = 0.0;
                    }
                    let was = self.matrix.mono_now();
                    self.matrix.process(read);
                    if !self.matrix.mono_now() {
                        self.mono_from = i64::MAX;
                    } else if !was {
                        self.mono_from = self.end + k as i64;
                    }
                    for (i, frame) in read.chunks_exact(ch).enumerate() {
                        let slot = (self.end as usize + i) % self.cap;
                        for (c, &x) in frame.iter().enumerate() {
                            self.buf[c * self.cap + slot] = x;
                        }
                    }
                    self.end += k as i64;
                }
                SourceRead::End => self.source_ended = true,
                SourceRead::Frames(_) | SourceRead::NotReady => return,
            }
        }
    }

    /// Sample of channel `c` at source frame `f`; 0 before the song or past the end.
    fn get(&self, c: usize, f: i64) -> f32 {
        if f < 0 || f >= self.end {
            return 0.0;
        }
        let oldest = self.end - self.cap as i64;
        debug_assert!(
            f >= oldest,
            "frame {f} left the history (end {}, {} frames): raise HISTORY_SECONDS",
            self.end,
            self.cap
        );
        if f < oldest {
            return 0.0;
        }
        self.buf[c * self.cap + f as usize % self.cap]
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
    /// The engine's channel count: `channels`, or 1 (fed the channel mean, output copied).
    ech: usize,
    block: usize,
    /// Produced, not yet output: planar audio and the source frame of each frame.
    buf: Vec<f32>,
    pos_buf: Vec<f64>,
    len: usize,
    /// Next source frame to feed the engine (negative: silence before the song).
    in_pos: i64,
    pad: usize,
    drop_left: usize,
    /// Output before this source frame is discarded.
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
        let ech = s.as_ref().map_or(channels, |s| s.config().channels);
        Self {
            s,
            channels,
            ech,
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
        self.drop_left = 0;
        self.ech = s.config().channels;
        self.s.replace(s)
    }

    /// A one-channel engine in a multichannel chain.
    fn mono(&self) -> bool {
        self.s.is_some() && self.ech < self.channels
    }

    fn warming(&self) -> bool {
        self.drop_left > 0 || self.junction.is_some() || self.clock.pos < self.target
    }

    fn rt_safe(&self) -> bool {
        self.s.as_ref().is_some_and(Stretcher::live_changes_rt_safe)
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

    fn latency(&self) -> (usize, usize) {
        match self.s.as_ref() {
            Some(s) if s.config().mode == ProcessMode::RealTime => {
                let lat = s.latency();
                (lat.start_pad, lat.start_delay)
            }
            _ => (0, 0),
        }
    }

    /// Estimated engine frames (input + output) to prime this lane at speed `speed`.
    fn prime_cost(&self, speed: f64) -> f64 {
        let (pad, delay) = self.latency();
        if self.fresh || self.drop_left > 0 {
            // The engine wants more than the pad before the delay comes out.
            return 2.0 * (pad + delay) as f64;
        }
        let stale = (self.in_pos as f64 - self.clock.pos).max(0.0);
        let speed = speed.max(0.1);
        stale / self.clock.speed.max(0.1) + 3.0 * pad as f64 * (1.0 + 1.0 / speed)
    }

    /// `rt-critical`, no engine work. Aim the lane at source frame `x` (see the module
    /// docs); the engine work happens in [`Lane::work`] or [`Lane::fill`].
    fn prime(&mut self, x: f64) {
        let x = x.round();
        self.len = 0;
        if self.s.is_none() {
            self.clock.reset(x, 1.0);
            return;
        }
        let (pad, delay) = self.latency();
        self.pad = pad;
        self.target = x;
        self.input_done = false;
        if self.fresh || self.drop_left > 0 {
            // A fresh engine: real audio as the start pad; its output is the start delay.
            let start = x as i64 - pad as i64;
            self.drop_left = delay;
            self.junction = None;
            let speed = self.s.as_ref().map_or(1.0, Stretcher::speed);
            self.clock.reset(x, speed);
            self.in_pos = start;
        } else {
            // A used engine: its in-flight input plays out, then 3 × pad of context before
            // `X` flushes what the old stretch left (2 × pad removed every artifact).
            let start = x as i64 - 3 * pad as i64;
            self.junction = Some((self.in_pos as f64, start as f64));
            self.in_pos = start;
        }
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

    /// `rt-critical`. Feed the engine the next block from the history. Returns the frames
    /// fed, or `None` if the source is not ready.
    fn feed<Src: Source>(
        &mut self,
        hist: &mut History,
        src: &mut Src,
        feed: &mut [f32],
    ) -> Option<usize> {
        let (ch, b) = (self.channels, self.block);
        let s = self.s.as_mut()?;
        let need = self.in_pos + b as i64;
        hist.ensure(src, need);
        let end = need.min(hist.end);
        if end < need && !hist.source_ended {
            return None;
        }
        let k = (end - self.in_pos).max(0) as usize;
        if self.ech < ch {
            // The mean is exact when the channels are equal (x + x and / 2 do not round).
            let scale = 1.0 / ch as f32;
            for (i, x) in feed[..k].iter_mut().enumerate() {
                let f = self.in_pos + i as i64;
                *x = (0..ch).map(|c| hist.get(c, f)).sum::<f32>() * scale;
            }
        } else {
            for (c, plane) in feed.chunks_mut(b).take(ch).enumerate() {
                for (i, x) in plane[..k].iter_mut().enumerate() {
                    *x = hist.get(c, self.in_pos + i as i64);
                }
            }
        }
        let last = hist.source_ended && end >= hist.end;
        let input = planes(feed, b, 0..k);
        s.process(&input[..self.ech], last);
        self.fresh = false;
        self.in_pos += k as i64;
        self.input_done = last;
        Some(k.max(1))
    }

    /// `rt-critical`. Engine work without audible output: drop the start delay, play out
    /// stale output, and discard until the clock reaches `goal`, spending at most `credit`
    /// engine frames (one feed may overshoot it; the debt carries over).
    fn work<Src: Source>(
        &mut self,
        goal: f64,
        credit: &mut f64,
        hist: &mut History,
        src: &mut Src,
        feed: &mut [f32],
        spare: &mut [f32],
    ) -> Work {
        let b = self.block;
        self.target = self.target.max(goal);
        loop {
            if self.drop_left == 0 && self.junction.is_none() && self.clock.pos >= self.target {
                return Work::Done;
            }
            if *credit <= 0.0 {
                return Work::Pending;
            }
            let Some(s) = self.s.as_mut() else {
                return Work::Done;
            };
            let Some(a) = s.available() else {
                return Work::Done;
            };
            if a == 0 {
                if self.input_done {
                    return Work::Done;
                }
                match self.feed(hist, src, feed) {
                    Some(k) => *credit -= k as f64,
                    None => return Work::Starved,
                }
                continue;
            }
            let mut k = a.min(b).min(credit.ceil().max(1.0) as usize);
            if self.drop_left > 0 {
                k = k.min(self.drop_left);
            } else {
                let to = self.junction.map_or(self.target, |(end, _)| end);
                let frames = (to - self.clock.pos) / self.clock.speed;
                k = k.min(frames.ceil().max(1.0) as usize);
            }
            let mut out = planes_mut(spare, b, 0..k);
            let got = s.retrieve(&mut out[..self.ech]);
            if got == 0 {
                return Work::Starved;
            }
            *credit -= got as f64;
            if self.drop_left > 0 {
                self.drop_left -= got.min(self.drop_left);
                continue;
            }
            for _ in 0..got {
                self.clock.step();
                if let Some((end, start)) = self.junction
                    && self.clock.pos >= end
                {
                    self.clock.pos = start + (self.clock.pos - end);
                    self.junction = None;
                }
            }
        }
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
        let (ech, b) = (self.ech, self.block);
        if self.s.is_none() {
            return self.fill_dry(n, hist, src);
        }
        while self.len < n {
            if self.warming() {
                // Only a lane started without background priming gets here (the first).
                let (goal, mut unlimited) = (self.target, f64::INFINITY);
                match self.work(goal, &mut unlimited, hist, src, feed, spare) {
                    Work::Starved => return Fill::Starved,
                    Work::Done | Work::Pending => {}
                }
                if self.warming() {
                    return Fill::Ended;
                }
                continue;
            }
            let Some(s) = self.s.as_mut() else {
                return Fill::Ended;
            };
            let Some(a) = s.available() else {
                return Fill::Ended;
            };
            if a > 0 {
                let k = a.min(b - self.len);
                let mut out = planes_mut(&mut self.buf, b, self.len..self.len + k);
                let got = s.retrieve(&mut out[..ech]);
                // An engine that reports output but delivers none: an underrun, never a
                // stale frame (review M1-06 #5).
                if got == 0 {
                    return Fill::Starved;
                }
                for c in ech..self.channels {
                    self.buf
                        .copy_within(self.len..self.len + got, c * b + self.len);
                }
                for i in 0..got {
                    self.pos_buf[self.len + i] = self.clock.step();
                }
                self.len += got;
                continue;
            }
            if self.input_done {
                return Fill::Ended;
            }
            if self.feed(hist, src, feed).is_none() {
                return Fill::Starved;
            }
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
    /// The dry lane is the audible one.
    dry_active: bool,
    /// While dry is audible, the stretch lane follows it at 1.0×.
    follow: bool,
    phase: Phase,
    /// Background engine credit (frames); negative after an overshooting feed.
    credit: f64,
    xfade_len: usize,
    /// Output frames so far (the grid counts in blocks of these).
    frames_out: u64,
    /// Requested bypass.
    bypass: bool,
    /// Output frame since which speed and pitch are exactly neutral.
    neutral_since: Option<u64>,
    neutral_hold: u64,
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
    /// Requested matrix settings (never processes audio); `hist.matrix` follows it.
    want: Matrix,
    eq: Eq,
    /// The user's EQ bypass (the EQ is also bypassed with the chain).
    eq_bypass: bool,
    gap: Gap,
    rate: u32,
    /// Source frame the history is read to while a gap or count-in is set (per grid cell).
    read_to: i64,
    /// A cue being mixed in (mono, at the chain's rate) and its next frame.
    cue: Option<Box<[f32]>>,
    cue_at: usize,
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
        let cap = ((HISTORY_SECONDS * f64::from(cfg.sample_rate)) as usize).max(HISTORY_FRAMES);
        let mut chain = Self {
            source,
            hist: History {
                buf: vec![0.0; ch * cap],
                cap,
                read_buf: vec![0.0; ch * b],
                channels: ch,
                block: b,
                end: 0,
                source_ended: false,
                matrix: Matrix::new(cfg.sample_rate, ch),
                mono_from: if ch == 1 { 0 } else { i64::MAX },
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
            follow: false,
            phase: Phase::Steady,
            credit: 0.0,
            xfade_len: ms_to_frames(CROSSFADE_MS, cfg.sample_rate).max(1),
            frames_out: 0,
            bypass: false,
            neutral_since: Some(0),
            neutral_hold: ms_to_frames(NEUTRAL_HOLD_MS, cfg.sample_rate) as u64,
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
            want: Matrix::new(cfg.sample_rate, ch),
            eq: Eq::new(cfg.sample_rate, ch),
            eq_bypass: false,
            gap: Gap::new(cfg.sample_rate),
            cue: None,
            cue_at: 0,
            rate: cfg.sample_rate,
            read_to: 0,
        };
        chain.apply_stretch_params();
        chain.stretch.prime(0.0);
        chain.dry.prime(0.0);
        chain
    }

    /// `rt-critical`. Fill `out` (interleaved; a trailing partial frame is left untouched)
    /// and report what was written. Never allocates, locks or blocks.
    pub fn process(&mut self, out: &mut [f32]) -> Rendered {
        let total = out.len() / self.channels;
        let b = self.block;
        let mut r = Rendered::default();
        while r.frames < total && !self.finished {
            let cell_left = b - (self.frames_out % b as u64) as usize;
            let mut n = (total - r.frames).min(cell_left);
            if self.gap_left > 0 || self.ended {
                let left = if self.ended {
                    self.tail_left
                } else {
                    self.gap_left
                };
                let k = n.min(left);
                for plane in self.work.chunks_mut(b) {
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
                self.frames_out += k as u64;
                continue;
            }
            if self.gap.resting() > 0 {
                let k = n.min(self.gap.resting());
                for plane in self.work.chunks_mut(b) {
                    plane[..k].fill(0.0);
                }
                self.run_eq(k);
                self.gap.shape(&mut self.work, b, k, self.frames_out, None);
                self.post(out, r.frames, k);
                r.frames += k;
                self.frames_out += k as u64;
                continue;
            }
            if cell_left == b {
                self.on_grid();
                // Read far enough ahead that a wrap is known before its fade-out starts
                // within this cell (≤ 2 blocks of playhead, ≤ 20 ms fade).
                let x = ms_to_frames(LOOP_XFADE_RANGE_MS.1, self.rate) as i64;
                self.read_to = self.source_position() as i64 + 2 * (b as i64 + x) + 1;
            }
            if self.gap.active() {
                self.hist.ensure(&mut self.source, self.read_to);
            }
            if let Phase::Xfade(x) = self.phase {
                n = n.min(self.xfade_len - x.at);
                if x.rho.is_none() {
                    self.measure_rho(x.from, x.to);
                }
            }
            let (from, to) = match self.phase {
                Phase::Xfade(x) => (x.from, Some(x.to)),
                _ => (self.audible(), None),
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
            while let Some(seam) = self.source.take_seam() {
                self.gap.push(seam);
            }
            let w = to.unwrap_or(from);
            let v = self.out_speed();
            let lane = pick(w, &self.stretch, &self.other, &self.dry);
            let bias = lane.s.as_ref().map_or(0.0, Stretcher::onset_bias) * f64::from(self.rate);
            let c = self
                .gap
                .cut(&lane.pos_buf[..k.min(lane.len)], v, self.frames_out, bias);
            if c < k {
                (k, starve, end) = (c, false, false);
            }
            if self.gap.resting() > 0 {
                continue;
            }
            self.mix(from, to, k);
            self.run_eq(k);
            let stamps = &pick(w, &self.stretch, &self.other, &self.dry).pos_buf[..k];
            self.gap
                .shape(&mut self.work, b, k, self.frames_out, Some(stamps));
            self.lane_mut(from).consume(k);
            if let Some(w) = to {
                self.lane_mut(w).consume(k);
            }
            if let Phase::Xfade(x) = &mut self.phase {
                x.at += k;
                if x.at >= self.xfade_len {
                    self.finish_xfade();
                }
            }
            self.post(out, r.frames, k);
            r.frames += k;
            self.frames_out += k as u64;
            self.started |= k > 0;
            if k < n {
                if end {
                    self.ended = true;
                } else if starve {
                    self.gap_left = b;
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
        let w = match self.phase {
            Phase::Xfade(x) => x.to,
            _ => self.audible(),
        };
        self.lane(w).next_pos()
    }

    /// Whether the dry lane is audible (bypass, or neutral settings held for
    /// [`NEUTRAL_HOLD_MS`]), counting a crossfade toward it.
    pub fn plays_dry(&self) -> bool {
        match self.phase {
            Phase::Xfade(x) => x.to == Which::Dry,
            _ => self.dry_active,
        }
    }

    /// Set the playback speed. Passed to the engine at once when its live changes are
    /// real-time safe; otherwise only stored (see [`Chain::stretch_change_pending`]).
    /// `rt-critical`.
    pub fn set_speed(&mut self, speed: Speed) {
        self.speed = speed;
        self.update_neutral();
        self.apply_stretch_params();
    }

    /// Set the pitch shift; same rules as [`Chain::set_speed`]. `rt-critical`.
    pub fn set_pitch(&mut self, pitch: Pitch) {
        self.pitch = pitch;
        self.update_neutral();
        self.apply_stretch_params();
    }

    /// `rt-critical`. Silence between loop passes, in output time (SPEC-LOOP-011): seconds
    /// (clamped to 0–[`MAX_GAP_SECS`](crate::gap::MAX_GAP_SECS), not scaled by speed) or
    /// beats (0–[`MAX_GAP_BEATS`](crate::gap::MAX_GAP_BEATS), SPEC-LOOP-032); NaN is
    /// ignored. Applies from the next wrap the source reports.
    pub fn set_gap(&mut self, len: GapLen) {
        self.gap.set_len(len);
    }

    /// `rt-critical`. Beat length in seconds of the original song, for gaps in beats and the
    /// count-in: `60 / BPM` with a tempo grid, else `(B − A) / beats_per_loop`
    /// (SPEC-LOOP-012 AC2). 0 (the default) turns both off; non-finite is ignored.
    pub fn set_beat_secs(&mut self, secs: f64) {
        self.gap.set_beat_secs(secs);
    }

    /// `rt-critical`. Count-in beats (clamped to 0–8; beat 1 accented). With `every_pass`
    /// the clicks play before each pass, as the last beats of the gap, which is lengthened
    /// to fit (SPEC-LOOP-012 AC3).
    pub fn set_count_in(&mut self, beats: u8, every_pass: bool) {
        self.gap.set_count_in(beats, every_pass);
    }

    /// `rt-critical`. Play the count-in at the next loop start the source reports
    /// ([`LoopReader::seek_loop_start`](crate::LoopReader::seek_loop_start)): its beats of
    /// clicks, the last one beat before the output frame that plays A, over silence (a
    /// pre-roll plays under them) (SPEC-LOOP-012 AC3/AC5). Audio still in the stretcher
    /// from before the seek plays first, without a fade-out: the caller fades its seek.
    pub fn start_count_in(&mut self) {
        self.gap.arm_count_in();
    }

    /// Mix `pcm` (mono, at the chain's rate) into every channel from the next output frame,
    /// once, after the stretcher, the EQ and the count-in and before volume and the
    /// limiter (like the count-in clicks): speed, pitch and EQ never touch it. A cue still
    /// playing is cut and `pcm` starts over. Returns the buffer it replaces, to be dropped
    /// off the real-time thread (`rt-critical`: neither allocates nor frees). Never set by
    /// an export.
    pub fn play_cue(&mut self, pcm: Box<[f32]>) -> Option<Box<[f32]>> {
        self.cue_at = 0;
        self.cue.replace(pcm)
    }

    /// Speed of the audible output (1.0 while the dry lane plays).
    fn out_speed(&self) -> f64 {
        if self.plays_dry() {
            1.0
        } else {
            self.speed.ratio()
        }
    }

    /// Set the volume in dB, from `f32::NEG_INFINITY` (mute) to [`MAX_VOLUME_DB`]; higher
    /// values are clamped and NaN is ignored (SPEC-PLAY-050). Glides over
    /// [`VOLUME_RAMP_MS`]. `rt-critical`.
    pub fn set_volume_db(&mut self, db: f32) {
        if db.is_nan() {
            return;
        }
        self.volume_db = db.min(MAX_VOLUME_DB);
        let gain = 10f32.powf(self.volume_db / 20.0);
        self.volume.set(gain, self.volume_len);
    }

    /// Turn process bypass on or off (SPEC-PLAY-041): the source plays unprocessed (no
    /// stretch or pitch; volume and the limiter still apply) from the current playhead,
    /// through an aligned crossfade. The EQ ramps to flat; the channel matrix stays. Speed,
    /// pitch and EQ stay stored. `rt-critical`.
    pub fn set_bypass(&mut self, on: bool) {
        self.bypass = on;
        self.eq.set_bypass(on || self.eq_bypass);
    }

    /// `rt-critical`. Set one EQ band (SPEC-DSP-010; clamped, 0.5 dB steps, ramped over
    /// 20 ms); returns the stored value. Out-of-range bands are ignored.
    pub fn set_eq_band(&mut self, band: usize, gain_db: f32) -> f32 {
        self.eq.set_band(band, gain_db)
    }

    /// `rt-critical`. Set all ten EQ bands.
    pub fn set_eq_bands(&mut self, gains_db: &[f32; BANDS]) {
        self.eq.set_bands(gains_db);
    }

    /// `rt-critical`. Set the EQ preamp (−12..=+6 dB); returns the stored value.
    pub fn set_eq_preamp(&mut self, db: f32) -> f32 {
        self.eq.set_preamp(db)
    }

    /// `rt-critical`. Apply an EQ preset (bands and preamp).
    pub fn apply_eq_preset(&mut self, preset: &Preset) {
        self.eq.apply_preset(preset);
    }

    /// `rt-critical`. Bypass the EQ alone (ramps to flat; the gains stay stored).
    pub fn set_eq_bypass(&mut self, on: bool) {
        self.eq_bypass = on;
        self.eq.set_bypass(on || self.bypass);
    }

    /// `rt-critical`. Set the channel mode (SPEC-PLAY-052); applies at the next grid point.
    pub fn set_channel_mode(&mut self, mode: ChannelMode) {
        self.want.set_mode(mode);
    }

    /// `rt-critical`. Set the balance, −100..=+100 (SPEC-PLAY-051); NaN is ignored.
    pub fn set_balance(&mut self, balance: f32) {
        self.want.set_balance(balance);
    }

    /// `rt-critical`. Mono processing (SPEC-PLAY-042): (L+R)/2 to both ears.
    pub fn set_mono_processing(&mut self, on: bool) {
        self.want.set_mono_processing(on);
    }

    /// The EQ (stored gains, preamp, bypass state).
    pub fn eq(&self) -> &Eq {
        &self.eq
    }

    /// Whether the user's EQ bypass is on (not counting chain bypass).
    pub fn eq_bypass(&self) -> bool {
        self.eq_bypass
    }

    /// The requested channel mode.
    pub fn channel_mode(&self) -> ChannelMode {
        self.want.mode()
    }

    /// The requested balance.
    pub fn balance(&self) -> f32 {
        self.want.balance()
    }

    /// Whether mono processing is requested.
    pub fn mono_processing(&self) -> bool {
        self.want.mono_processing()
    }

    /// `Some(n)` when the newest stretcher (pending, priming or playing) has a different
    /// channel count than the matrix settings want: 1 when both ears get one signal
    /// (`left`, `right`, `mono`, balance ±100, mono processing; SPEC-PLAY-052 AC3), else
    /// the chain's channels. Build and warm an `n`-channel instance off-thread (same rate,
    /// block, speed, pitch and quality) and [`Chain::swap_stretcher`] it.
    pub fn stretch_channels_pending(&self) -> Option<usize> {
        let want = if self.channels > 1 && self.want.mono_source() {
            1
        } else {
            self.channels
        };
        let incoming = match self.phase {
            Phase::Prep {
                lane: Which::Other, ..
            } => self.other.s.as_ref(),
            Phase::Xfade(x) if x.to == Which::Other => self.other.s.as_ref(),
            _ => None,
        };
        let newest = self
            .pending
            .as_ref()
            .or(incoming)
            .unwrap_or(self.stretcher());
        (newest.config().channels != want).then_some(want)
    }

    /// Switch the output limiter on (the default) or off; off, samples are hard-clamped to
    /// ±1.0 instead (SPEC-DSP-030 AC5, SPEC-DSP-031). `rt-critical`.
    pub fn set_limiter(&mut self, on: bool) {
        self.limiter.set_enabled(on);
    }

    /// Hand over a warmed-up stretcher (new quality, or new speed/pitch for an engine
    /// without real-time-safe live changes). It is primed in the background toward the
    /// playhead and crossfaded in without moving it (SPEC-PLAY-040 AC1); while the dry
    /// lane plays it replaces the idle engine. It gets the chain's speed and pitch if its
    /// live changes are real-time safe. A newer swap replaces one not started yet. Every
    /// instance the chain lets go waits in [`Chain::take_retired`]. `rt-critical`.
    ///
    /// The instance may have the chain's channel count or one channel (see
    /// [`Chain::stretch_channels_pending`]); a one-channel instance is accepted even when
    /// the settings want stereo. It is crossfaded in only once the matrix sends one signal
    /// and every frame it was fed is settled; if the settings are stereo when its priming
    /// ends, it is retired instead (or, while dry plays, it follows until a full-channel
    /// instance is swapped in).
    ///
    /// # Errors
    /// [`SwapError::Mismatch`] (instance retired) if its rate, channels or block size
    /// differ; [`SwapError::RetireFull`] (instance handed back) if the retire queue lacks
    /// room for what the swap will retire.
    #[must_use = "a rejected stretcher may be handed back and must not be dropped on the RT thread"]
    pub fn swap_stretcher(&mut self, new: S) -> Result<(), SwapError<S>> {
        let free = self.retired.iter().filter(|r| r.is_none()).count();
        let (a, b) = (self.stretcher().config(), new.config());
        let channels_ok = b.channels == self.channels || b.channels == 1;
        if (a.sample_rate, a.max_block) != (b.sample_rate, b.max_block) || !channels_ok {
            if free == 0 {
                return Err(SwapError::RetireFull(new));
            }
            self.retire(new);
            return Err(SwapError::Mismatch);
        }
        let swapping = match self.phase {
            Phase::Prep { lane, .. } => lane == Which::Other,
            Phase::Xfade(x) => x.to == Which::Other,
            Phase::Steady => false,
        };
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

    /// Clear the effects' filter state (the EQ's biquad memory; gains, ramps and the
    /// matrix are kept), so no tail of the old position rings into the new one. The
    /// engine calls it on a hard seek, together with the stretcher swap. `rt-critical`,
    /// no allocation.
    pub fn reset_effects(&mut self) {
        self.eq.reset();
    }

    /// Whether bypass is requested.
    pub fn bypass(&self) -> bool {
        self.bypass
    }

    /// Whether the limiter is on.
    pub fn limiter(&self) -> bool {
        self.limiter.enabled()
    }

    /// The highest limiter gain reduction, in dB (≥ 0), over the frames of the last
    /// [`Chain::process`] call only: each call replaces it, so a meter polling less often
    /// than the audio callback keeps its own maximum (SPEC-DSP-030 AC4; compare with
    /// [`crate::limiter::CLIP_INDICATOR_DB`]).
    pub fn gain_reduction_db(&self) -> f32 {
        self.gain_reduction_db
    }

    /// The clip light (SPEC-DSP-030 AC4): the limiter reduced gain by more than
    /// [`CLIP_INDICATOR_DB`] during the last [`Chain::process`] call.
    pub fn clipping(&self) -> bool {
        self.gain_reduction_db > CLIP_INDICATOR_DB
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

    fn update_neutral(&mut self) {
        let neutral = self.speed == Speed::NORMAL && self.pitch == Pitch::ZERO;
        if !neutral {
            self.neutral_since = None;
        } else if self.neutral_since.is_none() {
            self.neutral_since = Some(self.frames_out);
        }
    }

    /// Bypass, or neutral settings held long enough (at once before the first frame).
    fn wants_dry(&self) -> bool {
        let hold = if self.started { self.neutral_hold } else { 0 };
        self.bypass
            || self
                .neutral_since
                .is_some_and(|t| self.frames_out >= t + hold)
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

    /// Background work on lane `w` toward `goal`, with `credit` (or the chain's credit).
    fn work_lane(&mut self, w: Which, goal: f64, unlimited: bool) -> Work {
        let lane = match w {
            Which::Stretch => &mut self.stretch,
            Which::Other => &mut self.other,
            Which::Dry => return Work::Done,
        };
        let mut inf = f64::INFINITY;
        let credit = if unlimited {
            &mut inf
        } else {
            &mut self.credit
        };
        lane.work(
            goal,
            credit,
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
        let user = (self.speed.ratio(), f64::from(self.pitch.total_cents()));
        let follow = self.follow;
        for (lane, (speed, cents)) in [
            (&mut self.stretch, if follow { (1.0, 0.0) } else { user }),
            (&mut self.other, user),
        ] {
            if let Some(s) = lane.s.as_mut().filter(|s| s.live_changes_rt_safe()) {
                s.set_speed(speed);
                s.set_pitch_cents(cents);
                // Measured (tests/switch.rs): a change reaches the output about one start
                // pad behind the engine's input.
                let at = lane.in_pos as f64 - lane.pad as f64;
                lane.clock.push(at, s.speed());
            }
        }
    }

    /// `rt-critical`. Once per grid cell: phase changes, then background work. A cell
    /// that starts a crossfade does no background work, so the two engines of the
    /// crossfade are the only work in it.
    fn on_grid(&mut self) {
        self.sync_matrix();
        if !self.started {
            // Nothing has played: volume and EQ start at their settings, not gliding from
            // 0 dB / flat (M4-08 review: a seek at low volume blipped; SPEC-DSP-002,
            // SPEC-PLAY-050 AC2). A new chain is a seek or an export start.
            self.volume.snap();
            self.eq.snap();
        }
        match self.phase {
            Phase::Steady => self.apply_switches(),
            Phase::Prep { lane, at } if self.frames_out >= at => self.finish_prep(lane, at),
            _ => {}
        }
        let b = self.block as f64;
        let steady = (1.0 + self.speed.ratio()) * b;
        match self.phase {
            Phase::Prep { lane, .. } => {
                self.credit += PRIME_RATE * steady;
                let goal = self.lane(lane).target;
                if self.work_lane(lane, goal, false) == Work::Done {
                    self.credit = self.credit.min(0.0);
                }
            }
            Phase::Steady if self.follow => {
                self.credit += FOLLOW_RATE * b;
                // Aim at where dry will be at the next grid point (it moves one block per
                // cell), so the exit check there finds the engine aligned.
                let goal = self.dry.next_pos() + b;
                if self.work_lane(Which::Stretch, goal, false) == Work::Done {
                    self.credit = self.credit.min(0.0);
                }
            }
            _ => self.credit = self.credit.min(0.0),
        }
    }

    /// Start a pending switch, if any (grid point, no switch running).
    fn apply_switches(&mut self) {
        let first = !self.started;
        if let Some(new) = self.pending.take() {
            if first {
                if let Some(old) = self.stretch.install(new) {
                    self.retire(old);
                }
                self.apply_stretch_params();
                self.stretch.prime(0.0);
            } else if self.dry_active {
                if let Some(old) = self.stretch.install(new) {
                    self.retire(old);
                }
                self.follow = false;
                self.apply_stretch_params();
                self.start_prep(Which::Stretch);
            } else {
                self.other.install(new);
                self.apply_stretch_params();
                self.start_prep(Which::Other);
            }
            return;
        }
        let want = self.wants_dry();
        if want == self.dry_active {
            return;
        }
        if first {
            self.dry_active = want;
            self.follow = want && self.stretch.rt_safe();
            self.apply_stretch_params();
            return;
        }
        if want {
            let x = self.stretch.next_pos();
            self.dry.prime(x);
            self.phase = Phase::Xfade(Xfade {
                from: Which::Stretch,
                to: Which::Dry,
                at: 0,
                rho: None,
            });
        } else if self.follow {
            let (pos, dry) = (self.stretch.clock.pos, self.dry.next_pos());
            let ready = !self.stretch.warming() && pos >= dry && pos < dry + 1.0 + 1e-9;
            if ready && self.mono_ready(Which::Stretch, dry) == Some(true) {
                // Crossfade while the engine still runs at 1.0× (coherent with dry); it
                // gets the user's speed and pitch when the crossfade ends.
                self.phase = Phase::Xfade(Xfade {
                    from: Which::Dry,
                    to: Which::Stretch,
                    at: 0,
                    rho: None,
                });
            }
        } else {
            self.start_prep(Which::Stretch);
        }
    }

    /// Schedule priming lane `w` (Other: toward the stretch lane; Stretch: toward dry)
    /// for the cell where its estimated work is done at the budgeted rate.
    fn start_prep(&mut self, w: Which) {
        let (out_pos, out_speed) = if w == Which::Other {
            (self.stretch.next_pos(), self.stretch.clock.speed)
        } else {
            (self.dry.next_pos(), 1.0)
        };
        let speed = self.speed.ratio();
        let rate = PRIME_RATE * (1.0 + speed) * self.block as f64;
        let cells = (1.25 * self.lane(w).prime_cost(speed) / rate)
            .ceil()
            .max(1.0) as u64;
        let ahead = (cells * self.block as u64) as f64;
        self.lane_mut(w).prime(out_pos + ahead * out_speed);
        self.credit = 0.0;
        self.phase = Phase::Prep {
            lane: w,
            at: self.frames_out + cells * self.block as u64,
        };
    }

    /// The scheduled cell of a priming lane: finish, align, and crossfade (or follow).
    fn finish_prep(&mut self, w: Which, at: u64) {
        let b = self.block as u64;
        let goal = self.lane(w).target;
        let retry = Phase::Prep {
            lane: w,
            at: at + b,
        };
        if self.work_lane(w, goal, true) == Work::Starved {
            self.phase = retry;
            return;
        }
        let (out_pos, out_speed) = if w == Which::Other {
            (self.stretch.next_pos(), self.stretch.clock.speed)
        } else {
            (self.dry.next_pos(), 1.0)
        };
        let pos = self.lane(w).clock.pos;
        if pos < out_pos - 0.5 {
            // The outgoing lane ran faster than predicted: catch up (a little work).
            if self.work_lane(w, out_pos, true) == Work::Starved {
                self.phase = retry;
                return;
            }
        } else if pos > out_pos + out_speed {
            // It ran slower: wait for it.
            self.phase = retry;
            return;
        }
        let ready = self.mono_ready(w, out_pos);
        if w == Which::Other && ready.is_none() {
            // The settings went back to stereo while it primed: drop it (room was
            // reserved by `swap_stretcher`).
            if let Some(s) = self.other.s.take() {
                self.retire(s);
            }
            self.phase = Phase::Steady;
        } else if w == Which::Stretch && (self.wants_dry() || ready.is_none()) {
            // Stay on dry; a one-channel engine with a stereo target follows until a
            // full-channel engine is swapped in (`apply_switches` takes it first).
            self.follow = self.stretch.rt_safe();
            self.apply_stretch_params();
            self.phase = Phase::Steady;
        } else if ready == Some(false) {
            // A one-channel engine fed frames from before the matrix settled: they hold
            // the channel mean, not the one signal. Stay aligned and wait.
            self.phase = retry;
        } else if w == Which::Other {
            self.phase = Phase::Xfade(Xfade {
                from: Which::Stretch,
                to: Which::Other,
                at: 0,
                rho: None,
            });
        } else {
            self.phase = Phase::Xfade(Xfade {
                from: Which::Dry,
                to: Which::Stretch,
                at: 0,
                rho: None,
            });
        }
    }

    fn finish_xfade(&mut self) {
        let Phase::Xfade(x) = self.phase else {
            return;
        };
        self.phase = Phase::Steady;
        match x.to {
            Which::Other => {
                std::mem::swap(&mut self.stretch, &mut self.other);
                self.other.len = 0;
                if let Some(old) = self.other.s.take() {
                    self.retire(old);
                }
            }
            Which::Dry => {
                self.dry_active = true;
                self.stretch.len = 0;
                self.follow = self.stretch.rt_safe();
                self.apply_stretch_params();
            }
            Which::Stretch => {
                self.dry_active = false;
                if self.follow {
                    self.follow = false;
                    self.apply_stretch_params();
                }
            }
        }
    }

    /// `rt-critical`. Whether lane `w` may be crossfaded in at source frame `at`. Always
    /// `Some(true)` for a full-channel engine. A one-channel engine is fed the channel
    /// mean, which is the one signal only for frames the settled matrix covers
    /// ([`History::mono_from`]): `Some(true)` once its input around `at` (one start pad
    /// back) is all such frames, `Some(false)` until then, `None` if the target sends two
    /// signals (it must never play).
    fn mono_ready(&self, w: Which, at: f64) -> Option<bool> {
        let lane = self.lane(w);
        if !lane.mono() {
            return Some(true);
        }
        let m = &self.hist.matrix;
        if !m.mono_source() {
            return None;
        }
        let from = self.hist.mono_from.saturating_add(lane.latency().0 as i64);
        Some(m.mono_now() && at >= from as f64)
    }

    /// `rt-critical`. Bring the history's matrix to the requested settings, unless a
    /// one-channel engine is audible and they want two signals (held until a full-channel
    /// engine is swapped in; see the module docs).
    fn sync_matrix(&mut self) {
        let mono_audible = match self.phase {
            Phase::Xfade(x) => self.lane(x.from).mono() || self.lane(x.to).mono(),
            _ => self.lane(self.audible()).mono(),
        };
        if mono_audible && !self.want.mono_source() {
            return;
        }
        let (m, w) = (&mut self.hist.matrix, &self.want);
        if m.mode() != w.mode() {
            m.set_mode(w.mode());
        }
        if m.balance() != w.balance() {
            m.set_balance(w.balance());
        }
        if m.mono_processing() != w.mono_processing() {
            m.set_mono_processing(w.mono_processing());
        }
        if !self.started {
            // Nothing has played: no ramp from stereo, so a one-channel engine installed
            // first never reads frames matrixed during a ramp (round-2 review).
            m.snap();
        }
    }

    /// `rt-critical`. The EQ over the first `k` frames of `work`.
    fn run_eq(&mut self, k: usize) {
        let mut p = planes_mut(&mut self.work, self.block, 0..k);
        self.eq.process(&mut p[..self.channels]);
    }

    /// `rt-critical`. Measure the correlation of the two crossfading lanes over their
    /// first `min(block, crossfade)` frames (a fixed window, so block-size independent).
    fn measure_rho(&mut self, from: Which, to: Which) {
        let m = self.block.min(self.xfade_len);
        self.fill_lane(from, m);
        self.fill_lane(to, m);
        let (a, b) = (self.lane(from), self.lane(to));
        let m = m.min(a.len).min(b.len);
        let (mut ab, mut aa, mut bb) = (0.0f64, 0.0f64, 0.0f64);
        for c in 0..self.channels {
            for i in 0..m {
                let (x, y) = (
                    f64::from(a.buf[c * self.block + i]),
                    f64::from(b.buf[c * self.block + i]),
                );
                (ab, aa, bb) = (ab + x * y, aa + x * x, bb + y * y);
            }
        }
        let rho = if aa * bb > 1e-12 {
            ab / (aa * bb).sqrt()
        } else {
            1.0
        };
        if let Phase::Xfade(x) = &mut self.phase {
            // A pure tone can be near antiphase (ρ ≈ −0.9 measured); below −0.9 the boost
            // needed mid-fade (> 13 dB) would amplify estimation error instead.
            x.rho = Some(rho.clamp(-0.9, 1.0));
        }
    }

    /// `rt-critical`. Mix `k` frames of the audible lane(s) into `work`. During a
    /// crossfade the gains follow a raised cosine `w` from `from` to `to`, scaled by
    /// `1 / sqrt((1-w)² + w² + 2ρw(1-w))` so the expected power stays constant for the
    /// lanes' measured correlation ρ: equal gain (sum 1) for coherent, aligned lanes,
    /// near equal power for unrelated ones; no swell and no dip. Frames past a lane's
    /// buffer (an ended lane) count as silence.
    fn mix(&mut self, from: Which, to: Option<Which>, k: usize) {
        let b = self.block;
        let (at, rho) = match self.phase {
            Phase::Xfade(x) => (x.at, x.rho.unwrap_or(1.0)),
            _ => (0, 1.0),
        };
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
                        let t = (at + i) as f64 / len;
                        let w = 0.5 - 0.5 * (PI * t).cos();
                        let k =
                            1.0 / ((1.0 - w).powi(2) + w * w + 2.0 * rho * w * (1.0 - w)).sqrt();
                        (f64::from(xa) * (1.0 - w) * k + f64::from(xb) * w * k) as f32
                    }
                };
            }
        }
    }

    /// `rt-critical`. Volume and limiter for `k` frames of `work`, written to `out` at
    /// frame `at`.
    fn post(&mut self, out: &mut [f32], at: usize, k: usize) {
        let ch = self.channels;
        let cue = self.cue.as_deref().unwrap_or(&[]);
        for i in 0..k {
            let g = self.volume.next();
            let q = cue.get(self.cue_at + i).copied().unwrap_or(0.0);
            let frame = &mut out[(at + i) * ch..(at + i + 1) * ch];
            for (c, o) in frame.iter_mut().enumerate() {
                *o = (self.work[c * self.block + i] + q) * g;
            }
            self.limiter.process(frame);
        }
        self.cue_at = (self.cue_at + k).min(cue.len());
    }
}
