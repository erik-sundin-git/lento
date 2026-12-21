// SPDX-License-Identifier: GPL-3.0-or-later
//! Live playback: [`AudioPlayback`], the [`Playback`] that plays through an
//! `audio-out` stream with a render-ahead DSP thread.
//!
//! - The DSP thread runs the `dsp::Chain` about 50 ms ahead into a lock-free ring; the
//!   output callback only copies, fades (≤ 10 ms, `SPEC-PLAY-010` AC5) and publishes the
//!   playhead (see `rt.rs`).
//! - Settings reach the DSP thread through atomics. A seek (and a pause, which seeks to
//!   the heard position so play resumes exactly there) builds a new chain on the control
//!   thread from a spare, pre-warmed stretcher; a quality change swaps a new pre-warmed
//!   stretcher into the playing chain (`SPEC-PLAY-040`). Stretchers are built and warmed
//!   on a worker thread, so neither ever blocks the control loop.
//! - The position is the source frame at the DAC now: the callback maps the frame one
//!   output latency back to its source frame, the control thread extrapolates from that
//!   stamp to the stream clock's now (`SPEC-PLAY-012`).

mod looping;
mod position;
mod rt;
mod stepped;
mod worker;

#[cfg(test)]
mod cue_tests;
#[cfg(test)]
mod extras_tests;
#[cfg(test)]
mod fx_tests;
#[cfg(test)]
mod render_vs_live;
#[cfg(test)]
mod rt_tests;
#[cfg(test)]
mod stems_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod transitions_audio;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread::JoinHandle;

use lento_audio_out::{
    AudioOutput, DEFAULT_BUFFER_FRAMES, Event as OutEvent, OutputRequest, OutputStream,
};
use lento_decode::Pcm;
use lento_dsp::stretch::{MAX_CHANNELS, RubberBand, Stretcher};
use lento_dsp::{Matrix, StemMix, SwapError};
use lento_types::{Speed, StemLevel, Time};
use rtrb::{Consumer, Producer, PushError};

use crate::{
    EngineError, LoopSettings, Params, Playback, PlaybackEvent, StemTracks, TrainerSettings,
};
use looping::Input;
use rt::{Shared, ToDsp, Trash};
use stepped::Stepped;
use worker::{Key, Worker};

/// Pre-warmed spare stretchers kept ready, so a seek or pause rarely waits for one.
const SPARES: usize = 2;

/// The render-ahead ring, in seconds (at least two output buffers).
const RING_SECS: f64 = 0.05;

/// Output channels requested; the song's channels are mapped onto them.
const OUT_CHANNELS: u16 = 2;

/// Plays songs through an [`AudioOutput`] (the cpal backend, or `NullOutput` in tests).
///
/// One output stream is open while a song is attached, at the song's sample rate.
/// Everything here runs on the control thread; the real-time work runs on the DSP thread
/// and in the output callback.
pub struct AudioPlayback<O: AudioOutput> {
    output: O,
    params: Params,
    session: Option<Session<O::Stream>>,
    /// Warmed stretchers not in use yet.
    spares: Vec<(Key, RubberBand)>,
    /// Builds asked for and not back yet.
    in_flight: Vec<Key>,
    /// Set when a build failed; no more are asked for this key.
    failed: Option<Key>,
    /// The loop settings, the region only while looping is on.
    looping: LoopSettings,
    /// The trainer with its id and the passes heard (each new chain starts from them).
    trainer: (Option<TrainerSettings>, u32, u32),
    /// The speed (tenths) when the trainer was last set: a step kept at a stop is
    /// reported only while the engine still asks for it.
    stop_speed: i32,
    /// Declared last: dropped after the session, once its queue is drained.
    worker: Worker,
}

impl<O: AudioOutput> std::fmt::Debug for AudioPlayback<O> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioPlayback")
            .field("params", &self.params)
            .field("attached", &self.session.is_some())
            .field("spares", &self.spares.len())
            .finish_non_exhaustive()
    }
}

/// The attached song and its stream.
struct Session<S: OutputStream> {
    stream: S,
    pcm: Pcm,
    shared: Arc<Shared>,
    to_dsp: Producer<ToDsp>,
    trash: Consumer<Trash>,
    dsp: Option<JoinHandle<()>>,
    key: Key,
    rate: f64,
    /// The newest chain's generation (0: none sent yet).
    generation: u32,
    /// The playhead while nothing newer is heard: the last seek or pause target.
    target: f64,
    /// A seek waits for a spare stretcher.
    seek_pending: bool,
    /// A quality change waits for a spare stretcher.
    swap_pending: bool,
    playing: bool,
    end_sent: bool,
    /// The loop changed and the DSP thread has not been told yet.
    loop_dirty: bool,
    /// The pending seek starts the loop: pre-roll and count-in.
    loop_start: bool,
    /// The last loop start's target (s), while no other seek came: a pause still there
    /// (in the count-in) resumes with the count-in.
    loop_target: Option<f64>,
    /// Messages pushed to the DSP thread (wrapping), compared with [`Shared::wanted`].
    sent: u32,
    /// Wraps already reported, for a generation; ring underruns already reported.
    wraps: (u32, u32),
    underruns: u64,
    /// Stretchers retired by the chain (swaps completed), for tests.
    #[cfg_attr(not(test), allow(dead_code))]
    retired: usize,
    /// A cue sent while a seek waits: it starts on the new chain (a pause drops it).
    cue: Option<Box<[f32]>>,
    /// The stem mix (`SPEC-DSP-041`), and the levels wanted and those sent to the DSP thread.
    stems: StemState,
    levels: (Vec<StemLevel>, Vec<StemLevel>),
    /// Parent index per stem (nested names, ADR 0011), from the loaded `StemTracks`.
    stem_parents: Vec<Option<usize>>,
}

/// Where the one stem mix of the song is: it moves from chain to chain, never copied.
#[derive(Debug)]
enum StemState {
    /// The song plays.
    Off,
    /// Here, for the next chain (stems just loaded, or its send failed).
    Parked(StemMix),
    /// In the newest chain sent (later chains carry it over on the DSP thread).
    Live,
}

impl<S: OutputStream> Drop for Session<S> {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Some(h) = self.dsp.take() {
            h.thread().unpark();
            let _ = h.join();
        }
    }
}

impl<O: AudioOutput> AudioPlayback<O> {
    /// Play through `output`. Starts the worker thread.
    pub fn new(output: O) -> Result<Self, EngineError> {
        let worker = Worker::new().map_err(|_| EngineError::Thread("audio worker"))?;
        Ok(Self {
            output,
            params: Params::default(),
            session: None,
            spares: Vec::new(),
            in_flight: Vec::new(),
            failed: None,
            looping: LoopSettings::default(),
            trainer: (None, 0, 0),
            stop_speed: 0,
            worker,
        })
    }
}

impl<O> AudioPlayback<O>
where
    O: AudioOutput + Send + 'static,
    O::Stream: 'static,
{
    fn key(&self) -> Option<Key> {
        self.session.as_ref().map(|s| Key {
            quality: self.params.quality,
            ..s.key
        })
    }

    /// The one-channel key while the matrix sends one signal to both ears of a song with
    /// more channels (`SPEC-PLAY-052` AC3: half the stretcher work).
    fn mono_key(&self) -> Option<Key> {
        let key = self.key().filter(|k| k.channels > 1)?;
        let mut m = Matrix::new(key.rate, key.channels);
        m.set_mode(self.params.channel_mode);
        m.set_balance(self.params.balance);
        m.set_mono_processing(self.params.mono);
        m.mono_source().then_some(Key { channels: 1, ..key })
    }

    /// Open a stream and start a DSP thread for `pcm`.
    fn open(&self, pcm: &Pcm) -> Result<Session<O::Stream>, EngineError> {
        let channels = usize::from(pcm.channels());
        let rate = pcm.sample_rate();
        if !(1..=MAX_CHANNELS).contains(&channels) || rate == 0 {
            let what = format!("{channels} channels at {rate} Hz");
            return Err(EngineError::Output(format!("cannot play {what}")));
        }
        let out = usize::from(OUT_CHANNELS);
        let ring = (RING_SECS * f64::from(rate)).ceil() as usize;
        let ring = ring.max(2 * DEFAULT_BUFFER_FRAMES as usize);
        let shared = Arc::new(Shared::new(&self.params));
        let trainer = self.trainer.0.map_or(0, |_| self.trainer.1);
        shared.trainer.store(trainer, Ordering::Relaxed);
        let rt::Pipes {
            dsp,
            mut render,
            to_dsp,
            trash,
        } = rt::pipes(&shared, channels, out, rate, ring);
        let req = OutputRequest {
            sample_rate: Some(rate),
            channels: OUT_CHANNELS,
            buffer_frames: DEFAULT_BUFFER_FRAMES,
        };
        let callback = Box::new(move |buf: &mut [f32], t: &lento_audio_out::Timing| {
            render.render(buf, t);
        });
        let stream = self
            .output
            .open(req, callback)
            .map_err(|e| EngineError::Output(e.to_string()))?;
        let got = stream.config();
        if got.sample_rate != rate || got.channels != OUT_CHANNELS {
            // Resampling and other channel layouts are not supported yet.
            return Err(EngineError::Output(format!(
                "the output runs at {} Hz with {} channels; the song needs {rate} Hz",
                got.sample_rate, got.channels
            )));
        }
        // The ring keeps two of the granted periods queued (the callback raises it while
        // it is asked for more).
        shared.granted.store(got.buffer_frames, Ordering::Relaxed);
        let dsp = std::thread::Builder::new()
            .name("engine-dsp".into())
            .spawn(move || dsp.run())
            .map_err(|_| EngineError::Thread("dsp"))?;
        let session = Session {
            stream,
            pcm: pcm.clone(),
            shared,
            to_dsp,
            trash,
            dsp: Some(dsp),
            key: Key {
                rate,
                channels,
                quality: self.params.quality,
            },
            rate: f64::from(rate),
            generation: 0,
            target: 0.0,
            seek_pending: true,
            swap_pending: false,
            playing: false,
            end_sent: false,
            loop_dirty: false,
            loop_start: false,
            loop_target: None,
            sent: 0,
            wraps: (0, 0),
            underruns: 0,
            retired: 0,
            cue: None,
            stems: StemState::Off,
            levels: (Vec::new(), Vec::new()),
            stem_parents: Vec::new(),
        };
        // The stream runs (silent) for as long as the song is attached, so the callback
        // drops stale audio and the ring is full when play starts.
        session
            .stream
            .play()
            .map_err(|e| EngineError::Output(e.to_string()))?;
        Ok(session)
    }

    /// Housekeeping, on every call from the control thread: collect finished builds,
    /// drop trash off-thread, send a waiting seek or swap, and keep spares coming.
    fn service(&mut self) {
        while let Ok(b) = self.worker.built.try_recv() {
            if let Some(i) = self.in_flight.iter().position(|k| *k == b.key) {
                self.in_flight.swap_remove(i);
            }
            match b.stretcher {
                Ok(s) => self.spares.push((b.key, s)),
                Err(_) => self.failed = Some(b.key),
            }
        }
        let key = self.key();
        let mono = self.mono_key();
        let (keep, old): (Vec<_>, Vec<_>) = std::mem::take(&mut self.spares)
            .into_iter()
            .partition(|(k, _)| Some(*k) == key || Some(*k) == mono);
        self.spares = keep;
        if !old.is_empty() {
            self.worker.bury(old);
        }
        let Some(key) = key else { return };
        let Some(s) = self.session.as_mut() else {
            return;
        };
        while let Ok(t) = s.trash.pop() {
            s.retired += usize::from(matches!(t, Trash::Stretcher(_)));
            self.worker.bury(t);
        }
        sync_stems(s);
        if s.loop_dirty && s.generation != 0 {
            s.loop_dirty = s.to_dsp.push(ToDsp::Loop(self.looping)).is_err();
            s.sent = s.sent.wrapping_add(u32::from(!s.loop_dirty));
            unpark(s);
        }
        // The engine the chain asks for, if it asked after every message arrived.
        let wanted = s.shared.wanted.load(Ordering::Acquire);
        let asked = ((wanted >> 32) as u32 == s.sent).then_some(wanted as u32 as usize);
        let asked = asked
            .filter(|&n| n != 0)
            .map(|channels| Key { channels, ..key });
        let swap_key = if s.swap_pending {
            mono.or(Some(key))
        } else {
            asked
        };
        // While a one-channel spare is still being built, the seek's send is deferred to a
        // later tick, so the new chain starts on it (as the render does) instead of swapping
        // it in while playing (SPEC-EXP-001 AC1 with mono). `refills` builds it first.
        let mono_building = mono.is_some_and(|k| {
            self.in_flight.contains(&k) && !self.spares.iter().any(|(x, _)| *x == k)
        });
        if s.seek_pending {
            if !mono_building && let Some(st) = take_spare(&mut self.spares, key) {
                self.send_chain(st, mono);
            }
        } else if let Some(k) = swap_key
            && let Some(st) = take_spare(&mut self.spares, k)
        {
            self.send(ToDsp::Swap(st), k);
        }
        let keys: Vec<Key> = [mono, Some(key)]
            .into_iter()
            .flatten()
            .filter(|k| self.failed != Some(*k))
            .collect();
        let have = |k: Key| {
            self.spares.iter().filter(|(x, _)| *x == k).count()
                + self.in_flight.iter().filter(|x| **x == k).count()
        };
        for k in refills(&keys, have) {
            self.worker.build(k);
            self.in_flight.push(k);
        }
    }

    /// Start a new chain at the seek target, with a one-channel engine for `mono` if a
    /// spare is ready (installed before the first frame, `docs/api/dsp.md`).
    fn send_chain(&mut self, stretcher: RubberBand, mono: Option<Key>) {
        let one = mono.and_then(|k| take_spare(&mut self.spares, k));
        let Some(s) = self.session.as_mut() else {
            return;
        };
        let generation = s.generation.wrapping_add(1).max(1);
        let input = match std::mem::replace(&mut s.stems, StemState::Off) {
            StemState::Off => None,
            StemState::Parked(m) => Some(Input::Stems(m)),
            StemState::Live => Some(Input::Carry),
        };
        if input.is_some() {
            s.stems = StemState::Live;
        }
        let (pcm, at) = (&s.pcm, s.target);
        let mut live = rt::live_with(pcm, input, at, stretcher, &self.params, generation);
        if let Some(mut one) = one
            && let Err(SwapError::RetireFull(st)) = live.chain.swap_stretcher({
                one.set_formant_preserved(self.params.formant);
                Stepped::new(one, true)
            })
        {
            self.worker.bury(st);
        }
        rt::apply_loop(&mut live.chain, &self.looping);
        if let Some(cue) = s.cue.take() {
            live.chain.play_cue(cue);
        }
        if s.loop_start {
            rt::start_loop(&mut live.chain, &self.looping);
        }
        let (t, id, base) = self.trainer;
        if let Some(t) = t {
            // At the speed reached, whatever the control side has heard so far.
            live.chain.set_speed(t.speed_after(base));
        }
        live.trainer = t.map(|settings| rt::Run {
            settings,
            base,
            id,
            wraps: 0,
        });
        match s.to_dsp.push(ToDsp::Chain(live)) {
            Ok(()) => {
                s.sent = s.sent.wrapping_add(1);
                s.generation = generation;
                s.shared.flush.store(generation, Ordering::Release);
                s.seek_pending = false;
                s.loop_start = false;
                // The new chain has the new quality already.
                s.swap_pending = false;
                unpark(s);
            }
            Err(PushError::Full(mut m)) => {
                // Retried at the next tick: a mix it took stays here for it.
                if let ToDsp::Chain(l) = &mut m
                    && let Some(mix) = l.chain.source_mut().take_stems()
                {
                    s.stems = StemState::Parked(mix);
                }
                self.worker.bury(m);
            }
        }
    }

    fn send(&mut self, m: ToDsp, key: Key) {
        let Some(s) = self.session.as_mut() else {
            return;
        };
        match s.to_dsp.push(m) {
            Ok(()) => {
                s.sent = s.sent.wrapping_add(1);
                s.swap_pending = false;
                unpark(s);
            }
            Err(PushError::Full(ToDsp::Swap(st))) => self.spares.push((key, st)),
            Err(PushError::Full(m)) => self.worker.bury(m),
        }
    }

    /// Where the listener is, in source frames, and whether the song's end was heard.
    fn heard(&self) -> Option<(f64, bool)> {
        let s = self.session.as_ref()?;
        if !s.playing || s.seek_pending {
            return Some((s.target * s.rate, false));
        }
        match s.shared.stamp.load(16) {
            // The end was heard: the playhead stays at the end (`SPEC-PLAY-010` AC4).
            Some(st) if st.generation == s.generation && st.ended => {
                let end = match end_at_b(s) {
                    Some(b) => b as f64,
                    None => s.pcm.frames_ready() as f64,
                };
                Some((end, true))
            }
            Some(st) if st.generation == s.generation => {
                Some((st.frame_at(s.stream.now_ns(), s.rate), false))
            }
            // Nothing of the newest chain heard yet: it starts at the target.
            _ => Some((s.target * s.rate, false)),
        }
    }
}

/// B, if the newest chain ended there (the loop count, `SPEC-LOOP-013` AC2).
fn end_at_b<S: OutputStream>(s: &Session<S>) -> Option<u64> {
    let at_b = s.shared.end_gen.load(Ordering::Acquire) == s.generation;
    at_b.then(|| s.shared.end_at.load(Ordering::Relaxed))
}

/// The builds that top every key in `keys` up to `SPARES`, one per key per round in the
/// order given (the one-channel key first), so after `attach` the first two builds give a
/// spare of each and a seek waits for no more than that (`SPEC-PLAY-011` AC2).
fn refills(keys: &[Key], have: impl Fn(Key) -> usize) -> Vec<Key> {
    let need: Vec<usize> = keys
        .iter()
        .map(|&k| SPARES.saturating_sub(have(k)))
        .collect();
    let rounds = need.iter().copied().max().unwrap_or(0);
    (0..rounds)
        .flat_map(|r| keys.iter().zip(&need).filter(move |(_, n)| **n > r))
        .map(|(k, _)| *k)
        .collect()
}

fn take_spare(spares: &mut Vec<(Key, RubberBand)>, key: Key) -> Option<RubberBand> {
    let i = spares.iter().position(|(k, _)| *k == key)?;
    Some(spares.swap_remove(i).1)
}

/// The longest cue, in seconds: longer ones are cut.
const MAX_CUE_SECS: f64 = 2.0;

/// `samples` (mono at `from` Hz) at `to` Hz, linearly interpolated, at most
/// [`MAX_CUE_SECS`] long. Allocates: control thread only.
fn cue_at_rate(samples: &[f32], from: u32, to: f64) -> Box<[f32]> {
    let step = f64::from(from) / to;
    let n = ((samples.len() as f64 / step) as usize).min((MAX_CUE_SECS * to) as usize);
    let at = |j: usize| samples.get(j).copied().unwrap_or(0.0);
    (0..n)
        .map(|i| {
            let x = i as f64 * step;
            let (j, f) = (x as usize, x.fract() as f32);
            at(j) + (at(j + 1) - at(j)) * f
        })
        .collect()
}

/// A seek is pending: from now on everything in the ring is stale, so the callback fades
/// it out and plays silence until the new chain (with exactly this generation) arrives,
/// and the position (the target meanwhile) agrees with what is heard.
fn flush_now<S: OutputStream>(s: &mut Session<S>) {
    s.seek_pending = true;
    let next = s.generation.wrapping_add(1).max(1);
    s.shared.flush.store(next, Ordering::Release);
}

/// Send the stem levels that changed: to the parked mix at once (no chain has read it), or
/// to the DSP thread (later, if its queue is full).
fn sync_stems<S: OutputStream>(s: &mut Session<S>) {
    let (want, sent) = &mut s.levels;
    let mut pushed = false;
    match &mut s.stems {
        StemState::Off => {}
        StemState::Parked(_) if want == sent => {}
        StemState::Parked(m) => {
            for (i, l) in want.iter().enumerate() {
                rt::set_stem(m, i, *l);
            }
            sent.clone_from(want);
        }
        StemState::Live => {
            sent.resize(want.len(), StemLevel::default());
            for (i, (w, x)) in want.iter().zip(sent.iter_mut()).enumerate() {
                if w != x {
                    if s.to_dsp.push(ToDsp::Stem(i, *w)).is_err() {
                        break;
                    }
                    *x = *w;
                    s.sent = s.sent.wrapping_add(1);
                    pushed = true;
                }
            }
        }
    }
    if pushed {
        unpark(s);
    }
}

fn unpark<S: OutputStream>(s: &Session<S>) {
    if let Some(h) = &s.dsp {
        h.thread().unpark();
    }
}

impl<O> Playback for AudioPlayback<O>
where
    O: AudioOutput + Send + 'static,
    O::Stream: 'static,
{
    fn attach(&mut self, pcm: Pcm) -> Result<(), EngineError> {
        let session = self.open(&pcm)?;
        if let Some(old) = self.session.replace(session) {
            self.worker.bury(old);
        }
        self.service();
        Ok(())
    }

    fn detach(&mut self) {
        if let Some(old) = self.session.take() {
            self.worker.bury(old);
        }
    }

    fn play(&mut self) -> Result<(), EngineError> {
        self.service();
        let Some(s) = self.session.as_mut() else {
            return Ok(());
        };
        // Also restarts a stream the backend paused after a device loss.
        s.stream
            .play()
            .map_err(|e| EngineError::Output(e.to_string()))?;
        if !s.playing {
            let delay = (self.params.start_delay * s.rate).round() as u64;
            s.shared.delay.store(delay, Ordering::Release);
        }
        s.playing = true;
        s.end_sent = false;
        s.shared.playing.store(true, Ordering::Release);
        Ok(())
    }

    fn pause(&mut self) {
        let heard = self.position().secs();
        let Some(s) = self.session.as_mut().filter(|s| s.playing) else {
            return;
        };
        s.shared.playing.store(false, Ordering::Release);
        s.shared.delay.store(0, Ordering::Release);
        s.playing = false;
        s.cue = None;
        // Play resumes exactly where the listener was (`SPEC-PLAY-010` AC1): what is
        // still in the ring and the device buffer lies ahead of that, so start afresh.
        // Sent at the next tick, so a `Stop` (pause, then seek) builds one chain.
        s.target = heard;
        // Paused in the count-in (the playhead still at the loop start): it plays again
        // on resume (`SPEC-LOOP-012` AC3).
        let at = s.loop_target.filter(|t| (t - heard).abs() < 5e-4);
        (s.loop_start, s.loop_target) = (at.is_some(), at);
        flush_now(s);
    }

    fn seek(&mut self, pos: Time) {
        self.seek_as(pos, false);
    }

    fn seek_loop_start(&mut self, pos: Time) {
        self.seek_as(pos, true);
    }

    fn set_params(&mut self, params: &Params) {
        let quality_changed = params.quality != self.params.quality;
        self.params = *params;
        if let Some(s) = self.session.as_mut() {
            s.shared.set_params(params);
            s.swap_pending |= quality_changed;
            if quality_changed {
                self.failed = None;
            }
            unpark(s);
        }
        self.service();
    }

    fn position(&self) -> Time {
        let Some((frames, _)) = self.heard() else {
            return Time::ZERO;
        };
        let rate = self.session.as_ref().map_or(1.0, |s| s.rate);
        let mut secs = (frames / rate).max(0.0);
        if let Some(s) = &self.session
            && s.pcm.is_complete()
        {
            secs = secs.min(s.pcm.duration_secs());
        }
        Time::from_secs(secs)
    }

    fn poll_event(&mut self) -> Option<PlaybackEvent> {
        self.service();
        let ended = self.heard().is_some_and(|(_, e)| e);
        let s = self.session.as_mut()?;
        if s.playing && ended && !s.end_sent {
            s.end_sent = true;
            return Some(match end_at_b(s) {
                Some(_) => PlaybackEvent::LoopDone,
                None => PlaybackEvent::EndOfSong,
            });
        }
        // Only wraps of the newest chain: older ones heard after a seek belong to the loop
        // before it, which the control thread has stopped counting.
        let newest = |st: &position::Stamp| !s.seek_pending && st.generation == s.generation;
        if let Some(st) = s.shared.stamp.load(16).filter(newest) {
            let seen = if s.wraps.0 == st.generation {
                s.wraps.1
            } else {
                0
            };
            s.wraps = (st.generation, st.wraps.max(seen));
            if st.wraps > seen {
                self.trainer.2 = self.trainer.2.saturating_add(st.wraps - seen);
                return Some(PlaybackEvent::LoopWrapped {
                    count: st.wraps - seen,
                });
            }
        }
        let held = s.shared.held.swap(0, Ordering::Acquire);
        if held != 0 && self.trainer.0.is_none() && self.params.speed.tenths() == self.stop_speed {
            let speed = Speed::from_tenths(held).value;
            return Some(PlaybackEvent::TrainerStopped { speed });
        }
        // The render-ahead ring running dry is an xrun too.
        let underruns = s.shared.underruns.load(Ordering::Relaxed);
        if underruns > s.underruns {
            let count = (underruns - s.underruns).min(u64::from(u32::MAX)) as u32;
            s.underruns = underruns;
            return Some(PlaybackEvent::Xrun { count });
        }
        while let Some(e) = s.stream.poll_event() {
            match e {
                OutEvent::Xrun { count, .. } => return Some(PlaybackEvent::Xrun { count }),
                OutEvent::DeviceChanged => return Some(PlaybackEvent::DeviceChanged),
                // The backend rebuilt the stream paused; `play` restarts it. Repeats
                // are harmless: the control thread reports the first only.
                OutEvent::DeviceLost => return Some(PlaybackEvent::DeviceLost),
                _ => {}
            }
        }
        None
    }

    fn wants_poll(&self) -> bool {
        self.session.is_some() || !self.in_flight.is_empty()
    }

    fn set_loop(&mut self, settings: &LoopSettings) {
        self.looping = *settings;
        self.looping.region = settings.region.filter(|_| settings.enabled);
        if let Some(s) = self.session.as_mut() {
            s.loop_dirty = true;
        }
        self.service();
    }

    fn set_trainer(&mut self, trainer: Option<TrainerSettings>) {
        self.change_trainer(trainer, self.params.speed.tenths());
    }

    fn cancel_trainer(&mut self) {
        self.change_trainer(None, NO_STOP_SPEED);
    }

    fn play_cue(&mut self, samples: &[f32], rate: u32) {
        let Some(s) = self.session.as_mut().filter(|s| s.playing) else {
            return;
        };
        if samples.is_empty() || rate == 0 {
            return;
        }
        let cue = cue_at_rate(samples, rate, s.rate);
        if s.seek_pending {
            s.cue = Some(cue);
            return;
        }
        match s.to_dsp.push(ToDsp::Cue(cue)) {
            Ok(()) => {
                s.sent = s.sent.wrapping_add(1);
                unpark(s);
            }
            Err(PushError::Full(m)) => self.worker.bury(m),
        }
    }

    fn take_gain_reduction_db(&mut self) -> f32 {
        let s = self.session.as_ref();
        s.map_or(0.0, |s| {
            f32::from_bits(s.shared.gr.swap(0, Ordering::Relaxed))
        })
    }

    fn set_stems(&mut self, stems: Option<&StemTracks>) {
        let heard = self.position().secs();
        let Some(s) = self.session.as_mut() else {
            return;
        };
        let new = match stems.and_then(StemTracks::take) {
            Some(m) => StemState::Parked(m),
            None => StemState::Off,
        };
        let old = std::mem::replace(&mut s.stems, new);
        s.levels = (Vec::new(), Vec::new());
        s.stem_parents = stems.map_or_else(Vec::new, |t| t.pcm().parents().to_vec());
        if matches!((&old, &s.stems), (StemState::Off, StemState::Off)) {
            return;
        }
        // A new chain at the playhead reads the new source (built in `service`, off the
        // real-time threads), as a seek does; the old one goes to the trash with its mix.
        if !s.seek_pending {
            s.target = heard;
            (s.loop_start, s.loop_target) = (false, None);
            flush_now(s);
        }
        if let StemState::Parked(m) = old {
            self.worker.bury(m);
        }
        self.service();
    }

    fn set_stem_mix(&mut self, levels: &[StemLevel]) {
        if let Some(s) = self.session.as_mut() {
            // The nested-stem rule (ADR 0011) is applied here, on the control thread: the DSP
            // thread only gets plain per-stem levels (a parent with children is silent).
            s.levels.0 = lento_types::resolve_nested(levels, &s.stem_parents);
        }
        self.service();
    }
}

/// A `stop_speed` no params match: the stop keeps no rendered step.
const NO_STOP_SPEED: i32 = i32::MIN;

impl<O> AudioPlayback<O>
where
    O: AudioOutput + Send + 'static,
    O::Stream: 'static,
{
    /// A seek to `pos`, as the loop start (`rt::start_loop`) if `loop_start`.
    fn seek_as(&mut self, pos: Time, loop_start: bool) {
        if let Some(s) = self.session.as_mut() {
            s.target = pos.secs().max(0.0);
            s.end_sent = false;
            s.loop_start = loop_start;
            s.loop_target = loop_start.then_some(s.target);
            // A seek during the start delay cancels it.
            s.shared.delay.store(0, Ordering::Release);
            flush_now(s);
        }
        self.service();
    }

    /// Publishes `stop_speed` before the trainer id, so the DSP thread reads it with the stop.
    fn change_trainer(&mut self, trainer: Option<TrainerSettings>, stop_speed: i32) {
        let id = self.trainer.1.wrapping_add(1).max(1);
        self.trainer = (trainer, id, 0);
        self.stop_speed = stop_speed;
        if let Some(s) = &self.session {
            s.shared
                .stop_speed
                .store(self.stop_speed, Ordering::Release);
            s.shared
                .trainer
                .store(trainer.map_or(0, |_| id), Ordering::Release);
        }
    }
}
