// SPDX-License-Identifier: GPL-3.0-or-later
//! The real-time half of live playback: the DSP render step and the output callback.
//!
//! ```text
//! control ──ToDsp (rtrb)──▶ DSP thread ──samples + Marks (rtrb, ~50 ms)──▶ output callback
//!    ▲  ◀──Trash (rtrb)────┘   ▲ params (atomics)                  │ Stamp (seqlock)
//!    └─────────────────────────┴──────────────────────────────────┘
//! ```
//!
//! [`Dsp::step`] and [`Render::render`] are `rt-critical`: no allocation, locks,
//! syscalls, logging or panics. Everything that allocates (stretchers, chains) is built
//! on other threads and moved in through `rtrb` queues; what is replaced goes back the
//! same way to be dropped elsewhere.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU8, AtomicU32, AtomicU64, Ordering};
use std::time::Duration;

use lento_audio_out::Timing;
use lento_decode::{Cursor, Pcm, ReadStatus};
use lento_dsp::stretch::{RubberBand, Stretcher};
use lento_dsp::{Chain, GapLen, SeekSource, Source, SourceRead, StemMix, SwapError};
use lento_types::{Pitch, Speed, StemLevel};
use rtrb::{Consumer, Producer, PushError};

use super::looping::{Input, LoopSource};
use super::position::{History, Segment, StampCell};
use super::stepped::Stepped;
use crate::effects::{self, ChannelMode, EqSettings};
use crate::{EQ_BANDS, LoopSettings, Params, TrainerSettings};

/// Frames per DSP block: the chain's grid.
pub(crate) const BLOCK: usize = lento_dsp::stretch::LIVE_BLOCK;

/// How long the DSP thread sleeps when the ring is full or it has nothing to play.
const IDLE: Duration = Duration::from_millis(2);

/// The largest callback period the ring is sized for, in frames (a PipeWire or Pulse
/// quantum may be 2-4x the 1024 asked for). A bigger one is served with less headroom.
pub(crate) const MAX_PERIOD: usize = 8192;

/// Play, pause and seek fade over this long (`SPEC-PLAY-010` AC5: ≤ 10 ms).
const FADE_SECS: f64 = 0.005;

/// Reads the song for the chain, at this sample rate. `rt-critical`.
#[derive(Debug)]
pub(crate) struct CursorSource(pub Cursor, pub f64);

impl Source for CursorSource {
    fn read(&mut self, out: &mut [f32]) -> SourceRead {
        match self.0.read(out) {
            ReadStatus::Frames(n) => SourceRead::Frames(n),
            // Not decoded yet: the chain plays silence and holds the playhead; it retries
            // on its next block (M1-09a review: never clamp a seek to what is decoded).
            ReadStatus::NotReady => SourceRead::NotReady,
            ReadStatus::End => SourceRead::End,
        }
    }
}

impl SeekSource for CursorSource {
    fn seek(&mut self, frame: u64) {
        self.0.seek(frame as f64 / self.1);
    }
}

pub(crate) type LiveChain = Chain<LoopSource, Stepped>;

/// A chain playing from a seek target, built off the real-time threads.
pub(crate) struct Live {
    pub chain: LiveChain,
    /// Its generation: every seek (and pause) starts a new one.
    pub generation: u32,
    pub pcm: Pcm,
    pub ended: bool,
    pub trainer: Option<Run>,
    /// The effect settings the chain was built with.
    pub fx: Fx,
    /// The chain's speed before it was asked for the next step's speed ahead of the wrap
    /// (leaving the dry lane), while that step's split has not fired: the speed to go
    /// back to if the split is dropped, and the one the trainer has rendered so far.
    pub early: Option<Speed>,
    /// The last block's source frames per output frame and whether it was a gap rest:
    /// its last `latency_frames` play at the start of the next block.
    pub last: Option<(f64, bool)>,
}

/// The trainer on one chain (`SPEC-TRAIN-001`): `base` passes were heard before it
/// started, and `wraps` of its own wraps have their step applied. It is live while
/// `Shared::trainer` holds its `id`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Run {
    pub settings: TrainerSettings,
    pub base: u32,
    pub id: u32,
    pub wraps: u32,
}

impl std::fmt::Debug for Live {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Live")
            .field("generation", &self.generation)
            .finish_non_exhaustive()
    }
}

/// Control thread → DSP thread.
#[derive(Debug)]
pub(crate) enum ToDsp {
    /// Play this chain from now on (a seek).
    Chain(Box<Live>),
    /// Swap this pre-warmed stretcher into the current chain (a quality change).
    Swap(RubberBand),
    /// The loop settings (region `None`: off), as [`apply_loop`] sets them.
    Loop(LoopSettings),
    /// Mix this cue (mono, at the output rate) into the playing chain (`Chain::play_cue`).
    Cue(Box<[f32]>),
    /// One stem's level, for the chain's stem mix (`SPEC-DSP-041` AC4; it glides).
    Stem(usize, StemLevel),
}

/// DSP thread → control thread, to be dropped off the real-time threads.
#[derive(Debug)]
#[allow(dead_code)] // The payloads are only held, to be dropped on another thread.
pub(crate) enum Trash {
    Chain(Box<Live>),
    Stretcher(Stepped),
    Cue(Box<[f32]>),
}

/// A block of rendered frames in the ring and where in the song they came from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Mark {
    pub generation: u32,
    pub frames: u32,
    /// Source frame of the first frame, and source frames per output frame.
    pub src: f64,
    pub step: f64,
    /// The song's last block.
    pub end: bool,
    /// Loop wraps in this chain before its first frame.
    pub wraps: u32,
    /// A loop gap's rest (silence or count-in clicks): the playhead holds, but unlike
    /// the chain's start-up hold it is faded in like sound.
    pub rest: bool,
}

/// State shared by the control thread, the DSP thread and the callback: atomics only.
#[derive(Debug, Default)]
pub(crate) struct Shared {
    pub stop: AtomicBool,
    pub playing: AtomicBool,
    /// Blocks of older generations are stale: faded out and dropped by the callback.
    pub flush: AtomicU32,
    speed: AtomicI32,
    pitch: AtomicI32,
    volume: AtomicU32,
    bypass: AtomicBool,
    /// The running trainer's id (0: none); while it runs it owns the speed.
    pub trainer: AtomicU32,
    /// The speed (tenths) the control side had when it stopped the trainer: while it
    /// still asks for that, the chain keeps the speed the trainer left (stored before
    /// `trainer` is cleared).
    pub stop_speed: AtomicI32,
    /// That kept speed in tenths, for the control side (0: none).
    pub held: AtomicI32,
    /// Counts the DSP thread's idle waits (for tests: "it caught up").
    pub idle: AtomicU64,
    /// Counts the times the ring ran dry while audio was playing (for tests).
    pub underruns: AtomicU64,
    /// The granted period, and the largest callback of the last 0.5–1 s (written by the
    /// callback only), in frames: the DSP thread keeps twice the larger queued (the
    /// callback only plays what is queued when it starts). It decays, so one oversized
    /// callback does not delay changes for the rest of the session (`SPEC-PLAY-020` AC3).
    pub granted: AtomicU32,
    pub period: AtomicU32,
    pub stamp: StampCell,
    /// The effect settings (M4-08).
    fx: FxCells,
    /// Start delay frames left (`SPEC-LOOP-013` AC1): the callback plays silence first.
    pub delay: AtomicU64,
    /// A chain that ended at the loop count's B: the frame, then its generation.
    pub end_at: AtomicU64,
    pub end_gen: AtomicU32,
    /// The limiter's highest gain reduction since the control thread last took it (dB,
    /// `f32` bits; non-negative floats order like their bits).
    pub gr: AtomicU32,
    /// What the DSP thread last saw: messages received (high half) and the channel count
    /// the chain wants an engine built for (low half; 0: none), from
    /// `Chain::stretch_channels_pending` (`SPEC-PLAY-052` AC3).
    pub wanted: AtomicU64,
}

/// The effect settings the DSP thread applies to its chain. `rt-critical` to copy.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Fx {
    pub eq: EqSettings,
    pub mode: ChannelMode,
    pub balance: f32,
    pub mono: bool,
    pub limiter: bool,
    pub formant: bool,
}

impl Default for Fx {
    /// A new chain's: flat EQ, stereo, limiter on.
    fn default() -> Self {
        Self::of(&Params::default())
    }
}

impl Fx {
    pub(crate) fn of(p: &Params) -> Self {
        Self {
            eq: p.eq,
            mode: p.channel_mode,
            balance: p.balance,
            mono: p.mono,
            limiter: p.limiter,
            formant: p.formant,
        }
    }
}

/// [`Fx`] in atomics behind a sequence lock: `seq` is odd while a store is in progress, and
/// a load that overlapped a store is dropped (the next step loads again).
#[derive(Debug, Default)]
struct FxCells {
    seq: AtomicU32,
    bands: [AtomicU32; EQ_BANDS],
    preamp: AtomicU32,
    eq_bypass: AtomicBool,
    mode: AtomicU8,
    balance: AtomicU32,
    mono: AtomicBool,
    limiter: AtomicBool,
    formant: AtomicBool,
}

impl FxCells {
    /// The control thread is the only writer.
    fn store(&self, fx: &Fx) {
        let r = Ordering::Relaxed;
        self.seq.fetch_add(1, r);
        std::sync::atomic::fence(Ordering::Release);
        for (a, b) in self.bands.iter().zip(fx.eq.bands) {
            a.store(b.to_bits(), r);
        }
        self.preamp.store(fx.eq.preamp_db.to_bits(), r);
        self.eq_bypass.store(fx.eq.bypass, r);
        self.mode.store(effects::mode_index(fx.mode), r);
        self.balance.store(fx.balance.to_bits(), r);
        self.mono.store(fx.mono, r);
        self.limiter.store(fx.limiter, r);
        self.formant.store(fx.formant, r);
        self.seq.fetch_add(1, Ordering::Release);
    }

    /// A consistent copy and its `seq`, or `None` if a store was in progress. `rt-critical`.
    fn load(&self) -> Option<(u32, Fx)> {
        let seq = self.seq.load(Ordering::Acquire);
        if seq % 2 == 1 {
            return None;
        }
        let r = Ordering::Relaxed;
        let fx = Fx {
            eq: EqSettings {
                bands: std::array::from_fn(|i| f32::from_bits(self.bands[i].load(r))),
                preamp_db: f32::from_bits(self.preamp.load(r)),
                bypass: self.eq_bypass.load(r),
            },
            mode: effects::mode_at(self.mode.load(r)),
            balance: f32::from_bits(self.balance.load(r)),
            mono: self.mono.load(r),
            limiter: self.limiter.load(r),
            formant: self.formant.load(r),
        };
        std::sync::atomic::fence(Ordering::Acquire);
        (self.seq.load(r) == seq).then_some((seq, fx))
    }
}

/// Apply the effect settings in `fx` that differ from `old` (what the chain has), so an
/// unchanged EQ is not retargeted. `rt-critical`.
pub(crate) fn apply_fx(chain: &mut LiveChain, fx: &Fx, old: &Fx) {
    if fx.eq.bands != old.eq.bands {
        chain.set_eq_bands(&fx.eq.bands);
    }
    if fx.eq.preamp_db != old.eq.preamp_db {
        chain.set_eq_preamp(fx.eq.preamp_db);
    }
    if fx.eq.bypass != old.eq.bypass {
        chain.set_eq_bypass(fx.eq.bypass);
    }
    chain.set_channel_mode(fx.mode);
    chain.set_balance(fx.balance);
    chain.set_mono_processing(fx.mono);
    if fx.limiter != old.limiter {
        chain.set_limiter(fx.limiter);
    }
    formant(chain, fx.formant);
}

/// Formant preservation on the chain's engine (`SPEC-PLAY-030` AC6), checked every step
/// so an engine that takes over later gets it too. `rt-critical`.
fn formant(chain: &mut LiveChain, on: bool) {
    if chain.stretcher().formant_preserved() != on {
        chain.stretcher_mut().set_formant_preserved(on);
    }
}

impl Shared {
    pub(crate) fn new(p: &Params) -> Self {
        let s = Self::default();
        s.set_params(p);
        s
    }

    /// Hand new settings to the DSP thread.
    pub(crate) fn set_params(&self, p: &Params) {
        let r = Ordering::Release;
        self.speed.store(p.speed.tenths(), r);
        self.pitch.store(p.pitch.total_cents(), r);
        self.volume.store(p.volume_db.to_bits(), r);
        self.bypass.store(p.bypass, r);
        let fx = Fx::of(p);
        if self
            .fx
            .load()
            .is_none_or(|(seq, old)| old != fx || seq == 0)
        {
            self.fx.store(&fx);
        }
    }

    fn params(&self) -> (i32, i32, u32, bool) {
        let a = Ordering::Acquire;
        let (s, p) = (self.speed.load(a), self.pitch.load(a));
        (s, p, self.volume.load(a), self.bypass.load(a))
    }
}

/// Moves `t` to the control thread. If the queue is full (it is sized so it never is),
/// leak it rather than free memory on a real-time thread.
fn discard(trash: &mut Producer<Trash>, t: Trash) {
    if let Err(PushError::Full(t)) = trash.push(t) {
        std::mem::forget(t);
    }
}

/// The DSP thread: renders ahead into the ring.
#[derive(Debug)]
pub(crate) struct Dsp {
    shared: Arc<Shared>,
    inbox: Consumer<ToDsp>,
    trash: Producer<Trash>,
    samples: Producer<f32>,
    marks: Producer<Mark>,
    live: Option<Box<Live>>,
    /// The ring's capacity and the least it keeps queued, in output frames.
    capacity: usize,
    min_queued: usize,
    /// Frames queued for the current chain so far: after a seek it renders up to the
    /// target behind the stale audio, so the callback can switch over at once.
    fresh: usize,
    /// One block at the song's channel count.
    scratch: Vec<f32>,
    out_channels: usize,
    applied: Option<(i32, i32, u32, bool)>,
    /// The control side's speed at a trainer stop, while the chain keeps its own.
    hold: Option<i32>,
    /// The effect settings' `seq` last applied (`None`: a new chain), and what the chain has.
    fx: (Option<u32>, Fx),
    /// Messages received so far (wrapping), published with [`Shared::wanted`].
    received: u32,
    /// Every speed (by tenths from `Speed::MIN`) and pitch (by cents from `-MAX_CENTS`),
    /// built off the real-time thread, so the step never goes through the clamping
    /// constructors (their warning path formats strings).
    speeds: Vec<Speed>,
    pitches: Vec<Pitch>,
}

impl Dsp {
    #[cfg(test)]
    pub(super) fn live(&self) -> Option<&Live> {
        self.live.as_deref()
    }

    #[cfg(test)]
    pub(super) fn live_mut(&mut self) -> Option<&mut Live> {
        self.live.as_deref_mut()
    }

    /// Allocates; call off the real-time thread.
    pub(crate) fn new(
        shared: Arc<Shared>,
        inbox: Consumer<ToDsp>,
        trash: Producer<Trash>,
        samples: Producer<f32>,
        marks: Producer<Mark>,
        in_channels: usize,
        out_channels: usize,
    ) -> Self {
        let capacity = samples.buffer().capacity() / out_channels.max(1);
        Self {
            shared,
            inbox,
            trash,
            samples,
            marks,
            live: None,
            capacity,
            min_queued: capacity / 2,
            fresh: 0,
            scratch: vec![0.0; BLOCK * in_channels],
            out_channels,
            applied: None,
            hold: None,
            fx: (None, Fx::default()),
            received: 0,
            speeds: (Speed::MIN.tenths()..=Speed::MAX.tenths())
                .map(|t| Speed::from_tenths(t).value)
                .collect(),
            pitches: (-Pitch::MAX_CENTS..=Pitch::MAX_CENTS)
                .map(|c| Pitch::from_cents(c).value)
                .collect(),
        }
    }

    /// The thread body: render whenever there is room, sleep briefly otherwise. The sleep
    /// is the only syscall, and it is outside the render step.
    pub(crate) fn run(mut self) {
        while !self.shared.stop.load(Ordering::Acquire) {
            if !self.step() {
                self.shared.idle.fetch_add(1, Ordering::AcqRel);
                std::thread::park_timeout(IDLE);
            }
        }
        // Not real-time any more: what is left is dropped here.
    }

    /// Take messages, apply settings, render one block if there is room. Returns whether
    /// it did anything. `rt-critical`.
    pub(crate) fn step(&mut self) -> bool {
        let mut worked = self.receive();
        let mut params = self.shared.params();
        let Some(live) = self.live.as_deref_mut() else {
            return worked;
        };
        let id = self.shared.trainer.load(Ordering::Acquire);
        // The speed the trainer has rendered: not one asked for ahead of an unfired split.
        let held = live.early.unwrap_or(live.chain.speed()).tenths();
        if id == 0 && live.trainer.take().is_some() {
            // Stopped: keep a step already rendered, unless a new speed came with the stop.
            let stop = self.shared.stop_speed.load(Ordering::Acquire);
            if params.0 == stop {
                self.hold = Some(stop);
                if held != stop {
                    self.shared.held.store(held, Ordering::Release);
                }
            }
        }
        let training = live.trainer.is_some_and(|r| r.id == id && id != 0);
        if !training && drop_schedule(live) {
            // The chain went back to its speed from before the request: apply the
            // control side's settings afresh below.
            self.applied = None;
        }
        if training {
            params.0 = live.chain.speed().tenths();
        } else if self.hold == Some(params.0) {
            params.0 = held;
        } else {
            self.hold = None;
        }
        if self.applied != Some(params) {
            let (speed, pitch, volume, bypass) = params;
            let s = (speed - Speed::MIN.tenths()).max(0) as usize;
            let p = (pitch + Pitch::MAX_CENTS).max(0) as usize;
            let last = |n: usize| n.saturating_sub(1);
            let s = self.speeds.get(s.min(last(self.speeds.len())));
            let p = self.pitches.get(p.min(last(self.pitches.len())));
            if let (Some(&s), Some(&p)) = (s, p) {
                live.chain.set_speed(s);
                live.chain.set_pitch(p);
            }
            live.chain.set_volume_db(f32::from_bits(volume));
            live.chain.set_bypass(bypass);
            self.applied = Some(params);
        }
        if let Some((seq, fx)) = self.shared.fx.load()
            && self.fx.0 != Some(seq)
        {
            apply_fx(&mut live.chain, &fx, &self.fx.1);
            self.fx = (Some(seq), fx);
        }
        formant(&mut live.chain, self.fx.1.formant);
        // Ask for a one-channel (or a full) engine when the matrix wants it; the control
        // thread acts only on what was published after all its messages arrived.
        let want = live.chain.stretch_channels_pending().unwrap_or(0) as u64;
        let seen = u64::from(self.received) << 32;
        self.shared.wanted.store(seen | want, Ordering::Release);
        while let Some(s) = live.chain.take_retired() {
            worked = true;
            discard(&mut self.trash, Trash::Stretcher(s));
        }
        let och = self.out_channels;
        if live.ended || self.samples.slots() < BLOCK * och || self.marks.slots() < MARKS + 1 {
            return worked;
        }
        // Keep twice the largest callback queued (at least `min_queued`), counting only
        // this chain's frames while stale ones still wait to be dropped.
        let period = self.shared.period.load(Ordering::Relaxed);
        let period = period.max(self.shared.granted.load(Ordering::Relaxed)) as usize;
        let target = (2 * period).max(self.min_queued).min(self.capacity / 2);
        let queued = self.capacity - self.samples.slots() / och;
        if queued >= target && self.fresh >= target {
            return worked;
        }
        train(live, training, &self.speeds);
        let p0 = live.chain.source_position();
        let r = live.chain.process(&mut self.scratch);
        let p1 = live.chain.source_position();
        let gr = live.chain.gain_reduction_db();
        if gr > 0.0 && gr.is_finite() {
            self.shared.gr.fetch_max(gr.to_bits(), Ordering::Relaxed);
        }
        if let Some(run) = live.trainer.as_mut().filter(|_| training) {
            if live.chain.stretcher_mut().take_fired() {
                // The engine has the new speed from the wrap on; the chain learns it now.
                live.early = None;
                run.wraps += 1;
                let t = run
                    .settings
                    .tenths_after(run.base.saturating_add(run.wraps));
                live.chain.set_speed(speed_at(&self.speeds, t));
            }
            // Applied by the trainer: not set again from `params` (a second clock segment).
            if let Some(a) = self.applied.as_mut() {
                a.0 = live.chain.speed().tenths();
            }
        }
        let delay = live.chain.latency_frames() as f64;
        let mut frames = r.frames.min(BLOCK);
        // A block that is part sound, part gap rest averages its step: the position is
        // blurred by up to one block there, and the error does not accumulate.
        let step = if frames > 0 {
            (p1 - p0) / frames as f64
        } else {
            0.0
        };
        // Output frame k ≥ delay of this block plays source frame p0 + (k - delay) * step;
        // the frames before it are the last block's (`prev`): no jump where the step
        // changes, as into and out of a gap's rest.
        let src0 = p0 - delay * step;
        let rest = step == 0.0 && frames > 0 && r.starved == 0;

        let (prev, prev_rest) = live.last.unwrap_or((step, rest));
        if frames > 0 {
            live.last = Some((step, rest));
        }
        let mut end = r.ended;
        let src = live.chain.source_mut();
        // A real-time stretcher keeps going past the end (or the loop count's B): cut it
        // there (not across a wrap).
        let end_at = src.stop_at();
        let song_len = live.pcm.length().filter(|_| live.pcm.is_complete());
        if let Some(len) = end_at.or(song_len) {
            let (song, _, jump) = src.map(src0);
            let left = len as f64 - song;
            let wraps = jump.is_some_and(|j| j < src0 + frames as f64 * step);
            if step > 0.0 && !wraps && left < frames as f64 * step {
                frames = (left / step).ceil().clamp(0.0, frames as f64) as usize;
                end = true;
            }
        }
        // Before the chain's first frame (its look-ahead delay) the playhead holds.
        let hold = if src0 < 0.0 && step > 0.0 {
            ((-src0 / step).ceil() as usize).min(frames)
        } else {
            0
        };
        write_ring(&mut self.samples, &self.scratch, och, frames);
        self.fresh = self.fresh.saturating_add(frames);
        let generation = live.generation;
        let (song0, _, _) = src.map(0.0);
        let mut push = |frames: usize, src: f64, step: f64, wraps: u32, rest: bool, end: bool| {
            let m = Mark {
                generation,
                frames: frames as u32,
                src: src.max(0.0),
                step,
                end,
                wraps,
                rest,
            };

            let _ = self.marks.push(m);
        };
        if hold > 0 {
            push(hold, song0, 0.0, 0, false, false);
        }
        // One mark per run without a jump (a loop wrap splits the block), in two pieces:
        // the last block's delayed frames, then this block's (one piece if they agree).
        let same = prev == step && prev_rest == rest;
        let d = if same {
            hold
        } else {
            (delay as usize).max(hold).min(frames)
        };
        let pieces = [
            (hold, d, p0 - delay * prev, prev, prev_rest),
            (d, frames, src0, step, rest),
        ];
        for (i, &(k0, k1, base, step, rest)) in pieces.iter().enumerate() {
            let end = end && i == 1;
            let mut k = k0;
            while k < k1 || end {
                let read = base + k as f64 * step;
                let (song, wraps, jump) = src.map(read);
                let to = jump.filter(|_| step > 0.0);
                let to = to.map_or(k1, |j| (((j - base) / step).ceil() as usize).max(k + 1));
                let to = to.min(k1);
                push(to - k, song, step, wraps, rest, end && to == k1);
                if to == k1 {
                    break;
                }
                k = to;
            }
        }
        live.ended = end;
        if let (true, Some(b)) = (end, end_at) {
            self.shared.end_at.store(b, Ordering::Relaxed);
            self.shared.end_gen.store(generation, Ordering::Release);
        }
        true
    }

    fn receive(&mut self) -> bool {
        let mut got = false;
        while let Ok(m) = self.inbox.pop() {
            got = true;
            self.received = self.received.wrapping_add(1);
            match m {
                ToDsp::Chain(new) => {
                    self.applied = None;
                    self.hold = None;
                    self.fresh = 0;
                    // It was built with these; newer ones are applied at the next step.
                    self.fx = (None, new.fx);
                    let mut new = new;
                    if let Some(old) = self.live.as_deref_mut() {
                        new.chain.source_mut().adopt(old.chain.source_mut());
                    }
                    if let Some(old) = self.live.replace(new) {
                        discard(&mut self.trash, Trash::Chain(old));
                    }
                }
                ToDsp::Loop(l) => {
                    if let Some(live) = self.live.as_deref_mut() {
                        apply_loop(&mut live.chain, &l);
                    }
                }
                ToDsp::Stem(i, l) => {
                    let live = self.live.as_deref_mut();
                    if let Some(m) = live.and_then(|l| l.chain.source_mut().stems_mut()) {
                        set_stem(m, i, l);
                    }
                }
                // A cue replaced (or with no chain to play it) is dropped elsewhere.
                ToDsp::Cue(cue) => {
                    let old = match self.live.as_deref_mut() {
                        Some(live) => live.chain.play_cue(cue),
                        None => Some(cue),
                    };
                    if let Some(old) = old {
                        discard(&mut self.trash, Trash::Cue(old));
                    }
                }
                ToDsp::Swap(mut s) => match (self.live.as_deref_mut(), {
                    s.set_formant_preserved(self.fx.1.formant);
                    Stepped::new(s, false)
                }) {
                    (Some(live), s) => match live.chain.swap_stretcher(s) {
                        Ok(()) | Err(SwapError::Mismatch) => {}
                        Err(SwapError::RetireFull(s)) => {
                            discard(&mut self.trash, Trash::Stretcher(s));
                        }
                    },
                    (None, s) => discard(&mut self.trash, Trash::Stretcher(s)),
                },
            }
        }
        got
    }
}

/// Apply one stem's level (glides). `rt-critical`.
pub(crate) fn set_stem(mix: &mut StemMix, i: usize, l: StemLevel) {
    mix.set_gain_db(i, l.gain_db);
    mix.set_mute(i, l.mute);
    mix.set_solo(i, l.solo);
}

/// A speed from the table built off the real-time thread. `rt-critical`.
fn speed_at(speeds: &[Speed], tenths: i32) -> Speed {
    let i = (tenths - Speed::MIN.tenths()).max(0) as usize;
    speeds
        .get(i.min(speeds.len().saturating_sub(1)))
        .copied()
        .unwrap_or_default()
}

/// Schedule the trainer's step for the next wrap (`SPEC-TRAIN-001` AC3) on the engine,
/// at the input frame where it is heard from A on. While the dry lane plays at neutral
/// settings (100 %, bypass off), the chain is asked for the new speed two pads ahead of
/// the wrap instead, so its dry → engine crossfade (one grid cell plus 15 ms) is over at
/// the wrap; the split is scheduled once the chain has left dry, and `Stepped::set_speed`
/// holds the speed back for it. Fallbacks, set on the chain: bypass, a chain still dry
/// at the wrap and a same-speed step while dry once the playhead reaches the wrap (the
/// `pos < w` arm waits for it), an engine swapped in mid-chain (no input origin) when the
/// wrap is read. `rt-critical`.
pub(super) fn train(live: &mut Live, training: bool, speeds: &[Speed]) {
    let run = live.trainer.as_mut().filter(|_| training);
    let next = run.as_ref().map_or(0, |r| r.wraps + 1);
    let Some((run, w)) = run.zip(live.chain.source_mut().wrap_read(next)) else {
        drop_schedule(live);
        return;
    };
    let chain = &mut live.chain;
    let speed = speed_at(
        speeds,
        run.settings.tenths_after(run.base.saturating_add(next)),
    );
    let (dry, bypass, pos) = (chain.plays_dry(), chain.bypass(), chain.source_position());
    let current = chain.speed();
    let st = chain.stretcher_mut();
    let lead = 2 * st.pad();
    match st.input_frame(w) {
        Some(at) if !dry => st.schedule(Some((at, speed.ratio()))),
        Some(_) if !bypass && speed != current && pos + lead as f64 >= w as f64 => {
            live.early = Some(current);
            chain.set_speed(speed);
        }
        // Still dry before the wrap (the reader is past B already): wait, so a chain
        // leaving dry after an early request can still schedule the exact split.
        Some(_) if pos < w as f64 => st.schedule(None),
        _ => {
            st.schedule(None);
            if chain.source_mut().wrapped() >= next {
                chain.set_speed(speed);
                run.wraps = next;
                live.early = None;
            }
        }
    }
}

/// Drop an unfired split; a speed the chain was asked for ahead of it goes back to what
/// it was (the engine still runs at that), returning whether it did. `rt-critical`.
fn drop_schedule(live: &mut Live) -> bool {
    live.chain.stretcher_mut().schedule(None);
    match live.early.take() {
        Some(back) => {
            live.chain.set_speed(back);
            true
        }
        None => false,
    }
}

/// Hand the loop settings to a chain: region, crossfade and pre-roll to its reader, gap,
/// beat length (from the grid; 0 without one: beats and the count-in off) and count-in
/// to its gap stage. They apply from the next wrap. `rt-critical`.
pub(crate) fn apply_loop(chain: &mut LiveChain, l: &LoopSettings) {
    let src = chain.source_mut();
    src.set_pre_roll(l.pre_roll, l.pre_roll_every_pass);
    src.set_loop(l.region, l.crossfade_ms);
    src.set_count(l.count);
    chain.set_gap(l.gap.unwrap_or(GapLen::Seconds(0.0)));
    chain.set_beat_secs(l.grid.map_or(0.0, |g| g.beat_len()));
    chain.set_count_in(l.count_in, l.count_in_every_pass);
}

/// Start the loop on a new chain (after [`apply_loop`]): seek to A − pre-roll and arm
/// the count-in if one is set. `rt-critical`.
pub(crate) fn start_loop(chain: &mut LiveChain, l: &LoopSettings) {
    if chain.source_mut().seek_loop_start().is_some() && l.count_in > 0 {
        chain.start_count_in();
    }
}

/// Copy `frames` frames of `block` into the ring, mapping the song's channels to the
/// output's (mono to every channel; extra channels dropped). `rt-critical`.
pub(crate) fn write_ring(ring: &mut Producer<f32>, block: &[f32], och: usize, frames: usize) {
    let ich = (block.len() / BLOCK).max(1);
    let Ok(mut chunk) = ring.write_chunk(frames * och) else {
        return;
    };
    let (a, b) = chunk.as_mut_slices();
    let mut dst = a.iter_mut().chain(b.iter_mut());
    for frame in block.chunks_exact(ich).take(frames) {
        for c in 0..och {
            let v = if ich == 1 {
                frame.first()
            } else {
                frame.get(c)
            };
            if let Some(d) = dst.next() {
                *d = v.copied().unwrap_or(0.0);
            }
        }
    }
    chunk.commit_all();
}

/// The output callback: copies from the ring, fades, and publishes the playhead.
#[derive(Debug)]
pub(crate) struct Render {
    shared: Arc<Shared>,
    samples: Consumer<f32>,
    marks: Consumer<Mark>,
    /// The block being played and how many of its frames are used.
    cur: Option<(Mark, u32)>,
    gain: f32,
    fade_step: f32,
    channels: usize,
    rate: f64,
    /// Output frames rendered so far.
    counter: u64,
    history: History,
    /// The last source frame played and its generation: where silence holds.
    last: (u32, f64),
    last_wraps: u32,
    /// The generation whose end was played (0: none).
    ended: u32,
    /// A newer chain was held back for lack of queued frames (an underrun), since the
    /// flush value beside it.
    deferred: Option<u32>,
    /// The last frame written, for fading out when the ring runs dry mid-callback.
    tail: [f32; TAIL],
    /// The largest callback of the previous and the current window, and frames into it.
    peak: (u32, u32),
    window: u64,
}

/// Output channels remembered in [`Render::tail`].
const TAIL: usize = 8;

impl Render {
    pub(crate) fn new(
        shared: Arc<Shared>,
        samples: Consumer<f32>,
        marks: Consumer<Mark>,
        channels: usize,
        rate: u32,
    ) -> Self {
        Self {
            shared,
            samples,
            marks,
            cur: None,
            gain: 0.0,
            fade_step: (1.0 / (FADE_SECS * f64::from(rate)).max(1.0)) as f32,
            channels: channels.max(1),
            rate: f64::from(rate),
            counter: 0,
            history: History::default(),
            last: (0, 0.0),
            last_wraps: 0,
            ended: 0,
            deferred: None,
            tail: [0.0; TAIL],
            peak: (0, 0),
            window: 0,
        }
    }

    /// Fill `out` (interleaved). `rt-critical`.
    pub(crate) fn render(&mut self, out: &mut [f32], t: &Timing) {
        let ch = self.channels;
        let frames = out.len() / ch;
        let playing = self.shared.playing.load(Ordering::Acquire);
        let flush = self.shared.flush.load(Ordering::Acquire);
        if self.deferred.is_some_and(|f| f != flush) {
            self.deferred = None;
        }
        // The largest callback over the last 0.5–1 s (two half-second windows).
        self.peak.1 = self.peak.1.max(frames as u32);
        self.window += frames as u64;
        if self.window as f64 >= self.rate / 2.0 {
            (self.peak, self.window) = ((self.peak.1, 0), 0);
        }
        let period = self.peak.0.max(self.peak.1);
        self.shared.period.store(period, Ordering::Relaxed);
        // Only the blocks already in the ring when the callback starts: one pushed while it
        // runs waits for the next callback, so what is played depends on the ring's state,
        // not on how the DSP thread is scheduled meanwhile (M1-14).
        let mut ready = self.marks.slots();
        let mut i = if playing { self.wait(out) } else { 0 };
        // Stale audio was played or dropped in this callback: the newer chain starts now
        // only if enough of it is queued to fill the callback (else it would run dry right
        // after its first blocks); otherwise with the next callback.
        let mut flushed = false;
        while i < frames {
            if self.cur.is_none() && ready > 0 {
                let fresh = self.marks.peek().is_ok_and(|m| m.generation >= flush);
                if !(flushed && fresh) || self.queued_covers(ready, flush, frames - i) {
                    self.cur = self.marks.pop().ok().map(|m| (m, 0));
                    ready -= 1;
                    if fresh {
                        self.deferred = None;
                    }
                } else {
                    self.deferred = Some(flush);
                }
            }
            let Some((m, used)) = self.cur else {
                // Dry while the current chain plays, or a newer one held back: an underrun.
                // Not one: paused, the song's end, or a seek still waiting for its chain.
                let current = self.last.0 != 0 && self.last.0 >= flush;
                let dry = self.ended != self.last.0 && (current || self.deferred.is_some());
                if playing && dry {
                    self.shared.underruns.fetch_add(1, Ordering::Relaxed);
                }
                self.silence(out, i);
                break;
            };
            let left = m.frames - used;
            if left == 0 {
                self.finish(&m);
                continue;
            }
            let stale = m.generation < flush;
            flushed |= stale;
            if self.gain <= 0.0 && stale {
                if let Ok(c) = self.samples.read_chunk(left as usize * ch) {
                    c.commit_all();
                }
                self.cur = None;
                continue;
            }
            if self.gain <= 0.0 && !playing {
                self.silence(out, i);
                break;
            }
            let fade_out = stale || !playing;
            let mut n = (left as usize).min(frames - i);
            if fade_out {
                n = n.min((self.gain / self.fade_step).ceil().max(1.0) as usize);
            }
            // A hold (the chain's look-ahead silence before its first frame, or a starved
            // source) is not faded over: a fade-in starts with the first sound (M1-15).
            let hold = m.step == 0.0 && !m.end && !m.rest;
            let target = match (fade_out, hold) {
                (true, _) => 0.0,
                (false, true) => self.gain,
                (false, false) => 1.0,
            };
            if !self.copy(out, i, n, target) {
                // Cannot happen (samples are pushed before their mark); never desync.
                self.cur = None;
                self.silence(out, i);
                break;
            }
            let src = m.src + f64::from(used) * m.step;
            self.history.push(Segment {
                out: self.counter + i as u64,
                len: n as u64,
                src,
                step: m.step,
                generation: m.generation,
                ended: false,
                wraps: m.wraps,
            });
            self.last = (m.generation, src + n as f64 * m.step);
            self.last_wraps = m.wraps;
            i += n;
            let used = used + n as u32;
            self.cur = Some((m, used));
            if used == m.frames {
                self.finish(&m);
            }
        }
        let start = self.counter;
        self.counter += frames as u64;
        self.publish(start, t);
    }

    /// The start delay: silence at the start of `out` while the playhead holds, before
    /// anything queued plays (once older audio has faded out). Returns the frames used.
    /// `rt-critical`.
    fn wait(&mut self, out: &mut [f32]) -> usize {
        let ch = self.channels;
        let d = self.shared.delay.load(Ordering::Acquire);
        let n = d.min((out.len() / ch) as u64);
        let (a, q) = (Ordering::AcqRel, Ordering::Acquire);
        if n == 0 || self.gain > 0.0 || self.shared.delay.compare_exchange(d, d - n, a, q).is_err()
        {
            return 0;
        }
        let n = n as usize;
        out.get_mut(..n * ch).unwrap_or_default().fill(0.0);
        let (generation, src) = self.last;
        self.history.push(Segment {
            out: self.counter,
            len: n as u64,
            src,
            step: 0.0,
            generation,
            ended: false,
            wraps: self.last_wraps,
        });
        n
    }

    fn finish(&mut self, m: &Mark) {
        if m.end {
            self.ended = m.generation;
        }
        self.cur = None;
    }

    /// Whether the first `ready` marks hold `need` frames of generation `flush` or newer
    /// (or its end). Only looks: nothing is consumed.
    fn queued_covers(&mut self, ready: usize, flush: u32, need: usize) -> bool {
        let Ok(chunk) = self.marks.read_chunk(ready) else {
            return false;
        };
        let (a, b) = chunk.as_slices();
        let mut n = 0;
        for m in a.iter().chain(b.iter()).filter(|m| m.generation >= flush) {
            n += m.frames as usize;
            if m.end || n >= need {
                return true;
            }
        }
        false
    }

    /// Copy `n` frames into `out` at frame `at`, ramping the gain toward `target`.
    /// False if the ring holds fewer than `n` frames.
    fn copy(&mut self, out: &mut [f32], at: usize, n: usize, target: f32) -> bool {
        let ch = self.channels;
        let Ok(chunk) = self.samples.read_chunk(n * ch) else {
            return false;
        };
        let (a, b) = chunk.as_slices();
        let mut src = a.iter().chain(b.iter());
        let dst = out.get_mut(at * ch..(at + n) * ch).unwrap_or_default();
        for frame in dst.chunks_exact_mut(ch) {
            let delta = (target - self.gain).clamp(-self.fade_step, self.fade_step);
            self.gain = (self.gain + delta).clamp(0.0, 1.0);
            if self.gain < self.fade_step * 0.5 {
                self.gain = 0.0;
            }
            for (d, t) in frame.iter_mut().zip(self.tail.iter_mut()) {
                *d = src.next().copied().unwrap_or(0.0) * self.gain;
                *t = *d;
            }
        }
        chunk.commit_all();
        true
    }

    /// Silence from frame `at` to the end of `out`; the playhead holds.
    /// If audio was playing (an underrun), its last frame fades to zero over the fade
    /// time instead of stopping dead.
    fn silence(&mut self, out: &mut [f32], at: usize) {
        let ch = self.channels;
        let rest = out.get_mut(at * ch..).unwrap_or_default();
        rest.fill(0.0);
        if self.gain > 0.0 {
            let n = (self.gain / self.fade_step).ceil().max(1.0);
            for (k, frame) in rest.chunks_exact_mut(ch).take(n as usize).enumerate() {
                let g = 1.0 - (k as f32 + 1.0) / n;
                for (d, t) in frame.iter_mut().zip(self.tail.iter()) {
                    *d = t * g;
                }
            }
        }
        self.tail = [0.0; TAIL];
        self.gain = 0.0;
        let (generation, src) = self.last;
        self.history.push(Segment {
            out: self.counter + at as u64,
            len: (out.len() / ch).saturating_sub(at) as u64,
            src,
            step: 0.0,
            generation,
            ended: generation != 0 && self.ended == generation,
            wraps: self.last_wraps,
        });
    }

    /// Publish what is heard at the callback instant: the frame rendered one output
    /// latency ago (ADR 0003: latency from the callback timestamps, every callback).
    fn publish(&mut self, start: u64, t: &Timing) {
        let latency = t.playback_ns.saturating_sub(t.callback_ns) as f64 * self.rate / 1e9;
        let heard = start as f64 - latency;
        let mut s = self.history.stamp_at(heard).unwrap_or_default();
        s.callback_ns = t.callback_ns;
        s.playback_ns = t.playback_ns;
        self.shared.stamp.store(&s);
    }
}

/// The ring and queues between the threads, with both real-time ends.
#[derive(Debug)]
pub(crate) struct Pipes {
    pub dsp: Dsp,
    pub render: Render,
    pub to_dsp: Producer<ToDsp>,
    pub trash: Consumer<Trash>,
}

/// Marks per block at most: a hold, then the last block's delayed frames and this
/// block's, each split by a wrap.
const MARKS: usize = 5;

/// Messages to the DSP thread in flight at most; the trash queue holds more than they
/// can produce, so it never fills while the control thread drains it.
const INBOX: usize = 16;
const TRASH: usize = 64;

/// Build the pipes for a song with `in_channels` played on `out_channels` at `rate`.
/// The DSP thread keeps at least `ring_frames` queued, or twice the period if more (up
/// to [`MAX_PERIOD`]). Allocates.
pub(crate) fn pipes(
    shared: &Arc<Shared>,
    in_channels: usize,
    out_channels: usize,
    rate: u32,
    ring_frames: usize,
) -> Pipes {
    // Room for the largest target of stale frames plus as many of a new chain's.
    let target = ring_frames.max(2 * MAX_PERIOD);
    let blocks = (2 * target).div_ceil(BLOCK) + 2;
    let (samples_tx, samples_rx) = rtrb::RingBuffer::new(blocks * BLOCK * out_channels);
    let (marks_tx, marks_rx) = rtrb::RingBuffer::new(MARKS * blocks + 4);
    let (to_dsp, inbox) = rtrb::RingBuffer::new(INBOX);
    let (trash_tx, trash) = rtrb::RingBuffer::new(TRASH);
    let mut dsp = Dsp::new(
        shared.clone(),
        inbox,
        trash_tx,
        samples_tx,
        marks_tx,
        in_channels,
        out_channels,
    );
    dsp.min_queued = ring_frames;
    let render = Render::new(shared.clone(), samples_rx, marks_rx, out_channels, rate);
    Pipes {
        dsp,
        render,
        to_dsp,
        trash,
    }
}

/// [`live_with`] reading the song.
#[cfg(test)]
pub(crate) fn live(
    pcm: &Pcm,
    at_secs: f64,
    stretcher: RubberBand,
    params: &Params,
    generation: u32,
) -> Box<Live> {
    live_with(pcm, None, at_secs, stretcher, params, generation)
}

/// A chain for `pcm` (or `input`, its stems: `None` reads the song) starting at
/// `at_secs`, with `params` applied. Allocates; the stretcher must be warmed up already.
pub(crate) fn live_with(
    pcm: &Pcm,
    input: Option<Input>,
    at_secs: f64,
    stretcher: RubberBand,
    params: &Params,
    generation: u32,
) -> Box<Live> {
    let channels = usize::from(pcm.channels()).max(1);
    let rate = pcm.sample_rate();
    let input = input.unwrap_or_else(|| {
        Input::Song(CursorSource(Cursor::new(pcm.clone()), f64::from(rate)))
    });
    let mut source = LoopSource::reading(input, rate, channels);
    source.seek(pcm.frame_at(at_secs));
    let mut chain = Chain::new(source, Stepped::new(stretcher, true));
    chain.set_speed(params.speed);
    chain.set_pitch(params.pitch);
    chain.set_volume_db(params.volume_db);
    chain.set_bypass(params.bypass);
    // Before the first frame: the matrix snaps to it (`docs/api/dsp.md`). A seek's new
    // chain starts with clean filter state, so no EQ tail rings into the new position
    // (what `Chain::reset_effects` does for a seek inside one chain).
    let fx = Fx::of(params);
    apply_fx(&mut chain, &fx, &Fx::default());
    Box::new(Live {
        chain,
        generation,
        pcm: pcm.clone(),
        ended: false,
        trainer: None,
        fx,
        early: None,
        last: None,
    })
}
