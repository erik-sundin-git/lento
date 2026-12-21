// SPDX-License-Identifier: GPL-3.0-or-later
//! The control thread: owns the state machine, the settings and the current song.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, select};
use lento_decode::{DecodeError, DecodeJob, ErrorKind, Pcm, Progress, SongInfo, Source};
use lento_dsp::GapLen;
use lento_types::{LoopRegion, Pitch, RangeWarning, Speed, StemLevel, Time};

use crate::api::clamp_volume;
use crate::effects;
use crate::reaper::Reaper;
use crate::snapshot::{PlayerSnapshot, SnapshotCell};
use crate::{
    Command, EngineError, EngineWarning, Event, LoopSettings, PlayState, Playback, PlaybackEvent,
    TrainerSettings,
};

/// How often the control thread polls the decoder and the audio side while a song is
/// loaded or loading.
const TICK: Duration = Duration::from_millis(10);

/// How long shutdown waits for `open` threads and stuck decoders.
const OPENER_WAIT: Duration = Duration::from_secs(1);

/// How often `Event::Position` is sent while playing (`SPEC-PLAY-012`: at least 30 Hz).
const POSITION_EVERY: Duration = Duration::from_millis(30);

/// How fast the gain-reduction meter in the snapshot falls, in dB per second.
const GR_FALL_DB_PER_S: f32 = 20.0;

/// Messages from the engine's own helper threads.
pub(crate) enum Internal {
    /// `decode::open` finished for load `gen`.
    Opened(u64, Result<Box<Source>, DecodeError>),
    /// Decoding progress of the song opened by load `gen`.
    Progress(u64, Progress),
}

/// A decoded (or decoding) song.
struct Song {
    /// The load that opened it; tags its progress messages.
    generation: u64,
    pcm: Pcm,
    /// The background decode, until it ends.
    job: Option<DecodeJob>,
}

/// A song that is open and decoding but not playable yet: it replaces the current song
/// once its first chunk is decoded (`SPEC-PLAY-001` AC4).
struct Pending {
    info: SongInfo,
    song: Song,
}

pub(crate) struct Control<P> {
    playback: P,
    events: Sender<Event>,
    internal: Sender<Internal>,
    cell: Arc<SnapshotCell>,
    snap: PlayerSnapshot,
    /// Counts `Load` commands; results of older loads are ignored.
    load_gen: u64,
    song: Option<Song>,
    /// The next song, until its first chunk is decoded.
    pending: Option<Pending>,
    /// Where the most recent play began (`SPEC-PLAY-010` AC2).
    last_start: Time,
    loops: LoopSettings,
    /// Loop wraps heard since the loop started (`SPEC-LOOP-002` AC5).
    passes: u32,
    /// The running trainer and the passes heard since it started (`SPEC-TRAIN-001`).
    trainer: Option<(TrainerSettings, u32)>,
    /// Set by a `DeviceLost`, cleared by the next successful play.
    device_lost: bool,
    /// `open` threads, joined on shutdown.
    openers: Vec<JoinHandle<()>>,
    /// Drops songs (and joins their decode threads) off this thread.
    reaper: Reaper,
    /// The last position sent and when, for the playing position stream.
    sent: (Time, Instant),
    /// The current song's audio, shared read-only with front ends ([`Engine::song_pcm`]).
    ///
    /// [`Engine::song_pcm`]: crate::Engine::song_pcm
    current: SongSlot,
    /// When the gain-reduction meter was last updated.
    gr_at: Instant,
    /// The stem mix, one level per loaded stem (empty: the song plays).
    stems: Vec<StemLevel>,
}

/// The current song's audio for front ends: set before `Loaded` is sent, cleared on unload.
/// Only the control thread and front ends lock it, never an audio thread.
pub(crate) type SongSlot = Arc<Mutex<Option<Pcm>>>;

impl<P: Playback> Control<P> {
    pub(crate) fn new(
        playback: P,
        events: Sender<Event>,
        internal: Sender<Internal>,
        cell: Arc<SnapshotCell>,
        snap: PlayerSnapshot,
    ) -> Self {
        Self {
            playback,
            events,
            internal,
            cell,
            snap,
            load_gen: 0,
            song: None,
            pending: None,
            last_start: Time::ZERO,
            loops: LoopSettings::default(),
            passes: 0,
            trainer: None,
            device_lost: false,
            openers: Vec::new(),
            reaper: Reaper::new("engine-reaper"),
            sent: (Time::ZERO, Instant::now()),
            current: SongSlot::default(),
            gr_at: Instant::now(),
            stems: Vec::new(),
        }
    }

    /// The slot that holds the current song's audio.
    pub(crate) fn song_slot(&self) -> SongSlot {
        self.current.clone()
    }

    fn set_current(&self, pcm: Option<Pcm>) {
        *self.current.lock().unwrap_or_else(PoisonError::into_inner) = pcm;
    }

    /// The thread body: runs until `Shutdown` or until every `Engine` handle is gone.
    pub(crate) fn run(mut self, commands: Receiver<Command>, internal: Receiver<Internal>) {
        self.playback.set_params(&self.snap.params);
        loop {
            let busy = self.snap.loading
                || self.song.is_some()
                || self.pending.is_some()
                || self.playback.wants_poll();
            let timeout = if busy {
                TICK
            } else {
                Duration::from_secs(3600)
            };
            select! {
                recv(commands) -> c => match c {
                    Ok(Command::Shutdown) | Err(_) => break,
                    Ok(c) => self.command(c),
                },
                recv(internal) -> m => if let Ok(m) = m { self.internal(m) },
                default(timeout) => {}
            }
            // The decode thread sends its last progress before it exits: report that
            // progress before `tick` reports `Decoded`.
            if self.decode_finished() {
                internal.try_iter().for_each(|m| self.internal(m));
            }
            self.tick();
        }
        self.shutdown();
    }

    /// Send an event. The snapshot is published first, so a front end that reacts to an
    /// event never reads an older state.
    fn emit(&self, e: Event) {
        self.cell.store(&self.snap);
        let _ = self.events.send(e);
    }

    fn emit_position(&mut self) {
        self.sent = (self.snap.position, Instant::now());
        self.emit(Event::Position {
            pos: self.snap.position,
        });
    }

    /// Drop the pending song off this thread: its decode may be stuck on I/O.
    fn drop_pending(&mut self) {
        if let Some(p) = self.pending.take() {
            self.reaper.bury(p);
        }
    }

    fn set_state(&mut self, s: PlayState) {
        if self.snap.state != s {
            // With the playhead of now, not of the last tick: a front end that sees the
            // song end (or a pause) reads where it stopped (M1-14).
            if self.song.is_some() {
                self.snap.position = self.playback.position();
            }
            self.snap.state = s;
            self.emit(Event::StateChanged(s));
        }
    }

    fn reject(&self, c: &Command) {
        self.emit(Event::Warning(EngineWarning::Rejected {
            command: c.name(),
            state: self.snap.state,
        }));
    }

    fn command(&mut self, c: Command) {
        use PlayState::{Paused, Playing, Ready};
        let state = self.snap.state;
        match (&c, state) {
            (Command::Load { path }, _) => self.load(path.clone()),
            (Command::Unload, PlayState::Empty) => self.reject(&c),
            (Command::Unload, _) => {
                self.load_gen += 1;
                self.drop_pending();
                self.snap.loading = false;
                self.stop_trainer(true);
                self.unload();
                self.set_state(PlayState::Empty);
            }
            (Command::Play | Command::TogglePlay, Ready | Paused) => self.play(),
            (Command::Pause | Command::TogglePlay, Playing) => {
                self.playback.pause();
                self.set_state(Paused);
            }
            (Command::Stop, Playing | Paused) => {
                // Rewind on stop goes back from where it stopped, instead of to the last
                // start point (`SPEC-PLAY-010` AC3); the seek clamps at 0.
                let back = self.snap.params.rewind_on_stop;
                let to = if back > 0.0 {
                    Time::from_secs(self.playback.position().secs() - back)
                } else {
                    self.last_start
                };
                self.playback.pause();
                self.seek(to);
                self.set_state(Ready);
            }
            (Command::Seek { pos }, Ready | Playing | Paused) => self.seek(*pos),
            (Command::PlayFromA, Ready | Playing | Paused)
                if self.loops.region.is_some() && !self.snap.loading =>
            {
                // A − pre-roll (clamped by the seek), with the count-in if set.
                let a = self.loops.region.map_or(0.0, |r| r.a().secs());
                self.set_loop(|l| l.enabled = true);
                self.seek_to(Time::from_secs(a - self.loops.pre_roll), true);
                self.play_here();
            }
            (Command::StartTrainer(t), Ready | Playing | Paused)
                if self.loops.region.is_some() && !self.snap.loading =>
            {
                // The trainer goes to the audio side first: the seek below starts it.
                self.trainer = Some((*t, 0));
                self.playback.set_trainer(Some(*t));
                self.set_param(None, |p| p.speed = t.start);
                self.emit(Event::Trainer(t.progress(0, true)));
                self.command(Command::PlayFromA);
            }
            (Command::StopTrainer, _) => self.stop_trainer(true),
            (Command::PlayCue { samples, rate }, Playing) => self.playback.play_cue(samples, *rate),
            (Command::PlayCue { .. }, _) => {}
            (Command::LoadStems(t), _) => {
                let fits = self
                    .song
                    .as_ref()
                    .is_some_and(|s| t.format() == (s.pcm.sample_rate(), s.pcm.channels()));
                // A rejected load leaves them to the caller; an accepted one takes them.
                if !fits || self.snap.loading {
                    return self.reject(&c);
                }
                let Some(t) = t.claim() else {
                    return self.reject(&c);
                };
                self.stems = vec![StemLevel::default(); t.len()];
                self.playback.set_stems(Some(&t));
                self.playback.set_stem_mix(&self.stems);
            }
            (Command::UnloadStems, _) => self.drop_stems(),
            (Command::SetStem { stem, level }, _) if *stem < self.stems.len() => {
                if let Some(l) = self.stem_level(*level) {
                    self.stems[*stem] = l;
                    self.playback.set_stem_mix(&self.stems);
                }
            }
            (Command::SetStemMix(levels), _) if !self.stems.is_empty() => {
                let n = self.stems.len();
                let mut mix = vec![StemLevel::default(); n];
                for (m, l) in mix.iter_mut().zip(levels) {
                    *m = self.stem_level(*l).unwrap_or_default();
                }
                self.stems = mix;
                self.playback.set_stem_mix(&self.stems);
            }
            (Command::SetStem { .. } | Command::SetStemMix(_), _) => self.reject(&c),
            (Command::PlayFromLastStart, Ready | Playing | Paused) => {
                self.play_from(self.last_start);
            }
            // While a song loads, the loop is kept for it and fitted when it is ready.
            (Command::SetLoop(_) | Command::SetLoopRegion(_), _)
                if !state.has_song() && !self.snap.loading =>
            {
                self.reject(&c);
            }
            (Command::SetLoop(r), _) => {
                let r = if self.snap.loading { *r } else { self.fit(*r) };
                self.set_loop(|l| (l.region, l.enabled) = (r, r.is_some()));
            }
            (Command::SetLoopRegion(r), _) => {
                let r = if self.snap.loading {
                    Some(*r)
                } else {
                    self.fit(Some(*r))
                };
                self.set_loop(|l| l.region = r);
            }
            (Command::SetLooping(on), _) => self.set_loop(|l| l.enabled = *on),
            (Command::SetLoopCrossfade(ms), _) => {
                let (lo, hi) = lento_dsp::loop_reader::LOOP_XFADE_RANGE_MS;
                let ms = if ms.is_nan() { lo } else { ms.clamp(lo, hi) };
                self.set_loop(|l| l.crossfade_ms = ms);
            }
            (Command::SetTempoGrid(g), _) => self.set_loop(|l| l.grid = *g),
            (Command::SetPreRoll { secs, every_pass }, _) => {
                let max = lento_dsp::loop_reader::MAX_PRE_ROLL_SECS;
                let secs = self.clamped("pre-roll", *secs, max);
                self.set_loop(|l| (l.pre_roll, l.pre_roll_every_pass) = (secs, *every_pass));
            }
            (Command::SetGap(g), _) => {
                use lento_dsp::gap::{MAX_GAP_BEATS, MAX_GAP_SECS};
                let g = g.map(|g| match g {
                    GapLen::Seconds(v) => GapLen::Seconds(self.clamped("gap", v, MAX_GAP_SECS)),
                    GapLen::Beats(v) => GapLen::Beats(self.clamped("gap beats", v, MAX_GAP_BEATS)),
                });
                self.set_loop(|l| l.gap = g);
            }
            (Command::SetCountIn { beats, every_pass }, _) => {
                let max = lento_dsp::gap::MAX_COUNT_IN;
                let n = (*beats).min(max);
                if n != *beats {
                    self.warn_clamped("count-in", beats.to_string(), n.to_string());
                }
                self.set_loop(|l| (l.count_in, l.count_in_every_pass) = (n, *every_pass));
            }
            (Command::Nudge { delta }, Ready | Playing | Paused) => {
                let pos = self.playback.position().secs() + delta;
                self.seek(Time::from_secs(pos));
            }
            (Command::SetSpeed(r), _) => {
                self.stop_trainer(false);
                let c = Speed::from_ratio(*r);
                self.set_param(c.warning, |p| p.speed = c.value);
            }
            (Command::SetPitch { semitones, cents }, _) => {
                let c = Pitch::from_parts(*semitones, *cents);
                self.set_param(c.warning, |p| p.pitch = c.value);
            }
            (Command::SetVolume(db), _) => {
                let (v, w) = clamp_volume(*db);
                self.set_param(w, |p| p.volume_db = v);
            }
            (Command::SetQuality(q), _) => self.set_param(None, |p| p.quality = *q),
            (Command::SetBypass(b), _) => self.set_param(None, |p| p.bypass = *b),
            (Command::SetEq { band, db }, _) if *band < crate::EQ_BANDS => {
                let (v, w) = effects::band_db(*db);
                self.set_param(w, |p| p.eq.bands[*band] = v);
            }
            (Command::SetEqBands { bands, preamp_db }, _) => {
                let bands = bands.map(|b| {
                    let (v, w) = effects::band_db(b);
                    self.warn(w);
                    v
                });
                let (pre, w) = effects::preamp_db(*preamp_db);
                self.set_param(w, |p| (p.eq.bands, p.eq.preamp_db) = (bands, pre));
            }
            (Command::SetEqPreamp(db), _) => {
                let (v, w) = effects::preamp_db(*db);
                self.set_param(w, |p| p.eq.preamp_db = v);
            }
            (Command::SetEqBypass(on), _) => self.set_param(None, |p| p.eq.bypass = *on),
            (Command::SetChannelMode(m), _) => self.set_param(None, |p| p.channel_mode = *m),
            (Command::SetBalance(b), _) => {
                let (v, w) = effects::balance(*b);
                self.set_param(w, |p| p.balance = v);
            }
            (Command::SetMonoProcessing(on), _) => self.set_param(None, |p| p.mono = *on),
            (Command::SetLimiter(on), _) => self.set_param(None, |p| p.limiter = *on),
            (Command::SetFormant(on), _) => self.set_param(None, |p| p.formant = *on),
            (Command::SetRewindOnStop(s), _) => {
                let s = self.clamped("rewind on stop", *s, 99.0);
                self.set_param(None, |p| p.rewind_on_stop = s);
            }
            (Command::SetStartDelay(s), _) => {
                let s = self.clamped("start delay", *s, 30.0);
                self.set_param(None, |p| p.start_delay = s);
            }
            (Command::SetLoopCount(n), _) => {
                let used = n.map(|n| n.clamp(1, 999));
                if used != *n {
                    self.warn_clamped("loop count", format!("{n:?}"), format!("{used:?}"));
                }
                self.set_loop(|l| l.count = used);
            }
            _ => self.reject(&c),
        }
    }

    fn set_param(&mut self, warning: Option<RangeWarning>, f: impl FnOnce(&mut crate::Params)) {
        f(&mut self.snap.params);
        self.playback.set_params(&self.snap.params);
        self.warn(warning);
        self.emit(Event::ParamsChanged(self.snap.params));
    }

    fn warn(&self, warning: Option<RangeWarning>) {
        if let Some(w) = warning {
            self.emit(Event::Warning(EngineWarning::Clamped(w)));
        }
    }

    /// Stop the trainer, if running, keeping the speed (`SPEC-TRAIN-001` AC7).
    /// `keep: false` (an explicit speed follows) drops a step already rendered.
    fn stop_trainer(&mut self, keep: bool) {
        if let Some((t, passes)) = self.trainer.take() {
            if keep {
                self.playback.set_trainer(None);
            } else {
                self.playback.cancel_trainer();
            }
            self.emit(Event::Trainer(t.progress(passes, false)));
        }
    }

    /// `v` clamped to `0..=max` (NaN: 0), with a warning if it changed.
    fn clamped(&self, what: &'static str, v: f64, max: f64) -> f64 {
        let c = if v.is_nan() { 0.0 } else { v.clamp(0.0, max) };
        if c != v || v.is_nan() {
            self.warn_clamped(what, v.to_string(), c.to_string());
        }
        c
    }

    fn warn_clamped(&self, what: &'static str, requested: String, used: String) {
        let w = RangeWarning {
            what,
            requested,
            used,
        };
        self.emit(Event::Warning(EngineWarning::Clamped(w)));
    }

    /// Change the loop settings, tell the audio side and echo them. Passes count from 0
    /// again when the loop starts (it was off or had no region).
    fn set_loop(&mut self, f: impl FnOnce(&mut LoopSettings)) {
        let was = self.loops.enabled && self.loops.region.is_some();
        f(&mut self.loops);
        let l = self.loops;
        if !was {
            self.passes = 0;
        }
        if !self.snap.loading {
            self.playback.set_loop(&l);
        }
        self.emit(Event::LoopChanged(l));
    }

    /// A loop and a grid belong to a song: clear them (keeping the practice settings:
    /// crossfade, pre-roll, gap, count-in).
    fn clear_loop(&mut self) {
        if self.loops.region.is_some() || self.loops.grid.is_some() {
            self.set_loop(|l| {
                (l.region, l.enabled, l.grid) = (None, false, None);
            });
        }
    }

    /// `r` clamped to the song (`SPEC-LOOP-001` AC3), with a warning if it changed.
    fn fit(&self, r: Option<LoopRegion>) -> Option<LoopRegion> {
        let (r, d) = (r?, self.snap.duration);
        let Some(d) = d else { return Some(r) };
        let c = LoopRegion::new(r.a(), r.b(), d);
        if let Some(w) = c.warning {
            self.emit(Event::Warning(EngineWarning::Clamped(w)));
        }
        Some(c.value)
    }

    /// Re-fit the loop once the song length becomes known: a region set while the song
    /// was still decoding was not clamped (review M2-07a round 2).
    fn refit_loop(&mut self) {
        let fitted = self.fit(self.loops.region);
        if fitted != self.loops.region {
            self.set_loop(|l| l.region = fitted);
        }
    }

    /// Seek to `pos` and play, or keep playing from there (`SPEC-PLAY-011` AC3).
    fn play_from(&mut self, pos: Time) {
        self.seek(pos);
        self.play_here();
    }

    /// Play from the playhead just set, or keep playing from there.
    fn play_here(&mut self) {
        match self.snap.state {
            PlayState::Playing => self.last_start = self.snap.position,
            _ => self.play(),
        }
    }

    fn play(&mut self) {
        match self.playback.play() {
            Ok(()) => {
                self.device_lost = false;
                self.last_start = self.playback.position();
                self.set_state(PlayState::Playing);
            }
            Err(e) => self.emit(Event::Error(e)),
        }
    }

    /// Seek to `pos` clamped to the song (`SPEC-PLAY-011` AC4). While the length is
    /// unknown only the start clamps: a target not decoded yet waits for the decoder
    /// (M1-09a review), it is never clamped to what is decoded so far.
    fn seek(&mut self, pos: Time) {
        self.seek_to(pos, false);
    }

    /// [`Control::seek`], as the loop start (pre-roll and count-in) if `loop_start`.
    fn seek_to(&mut self, pos: Time, loop_start: bool) {
        let end = self.snap.duration.map_or(f64::INFINITY, Time::secs);
        let secs = pos.secs();
        let secs = if secs.is_nan() {
            0.0
        } else {
            secs.clamp(0.0, end)
        };
        let pos = Time::from_secs(secs);
        self.passes = 0;
        if loop_start {
            self.playback.seek_loop_start(pos);
        } else {
            self.playback.seek(pos);
        }
        self.snap.position = pos;
        self.emit_position();
    }

    /// Back to the song (`attach` and `detach` drop the audio side's stems themselves).
    fn drop_stems(&mut self) {
        if !self.stems.is_empty() {
            self.stems.clear();
            self.playback.set_stems(None);
        }
    }

    /// A stem level with its gain clamped to at most +6 dB (warned); NaN is rejected.
    fn stem_level(&self, l: StemLevel) -> Option<StemLevel> {
        let max = lento_dsp::stem_mix::MAX_STEM_GAIN_DB;
        if l.gain_db.is_nan() {
            self.warn_clamped("stem gain", "NaN".into(), "unchanged".into());
            return None;
        }
        let gain_db = l.gain_db.min(max);
        if gain_db != l.gain_db {
            self.warn_clamped("stem gain", l.gain_db.to_string(), gain_db.to_string());
        }
        Some(StemLevel { gain_db, ..l })
    }

    fn unload(&mut self) {
        self.stems.clear();
        self.set_current(None);
        if let Some(song) = self.song.take() {
            self.playback.detach();
            self.reaper.bury(song);
        }
        self.snap.duration = None;
        self.snap.position = Time::ZERO;
        self.last_start = Time::ZERO;
    }

    /// Start opening `path` on a helper thread. Any earlier load still opening is
    /// superseded: its result carries an old generation and is dropped.
    fn load(&mut self, path: PathBuf) {
        self.load_gen += 1;
        // A song still decoding its first chunk is superseded too (`SPEC-PLAY-001` AC7).
        self.drop_pending();
        let generation = self.load_gen;
        // The new song starts without the old one's loop; loop commands from now on are
        // for it (a front end restoring its session).
        self.snap.loading = false;
        self.stop_trainer(true);
        self.clear_loop();
        self.snap.loading = true;
        self.emit(Event::LoadStarted { path: path.clone() });
        if !self.snap.state.has_song() {
            self.set_state(PlayState::Loading);
        }
        let tx = self.internal.clone();
        let spawned = std::thread::Builder::new()
            .name("engine-open".into())
            .spawn(move || {
                let _ = tx.send(Internal::Opened(
                    generation,
                    lento_decode::open(&path).map(Box::new),
                ));
            });
        match spawned {
            Ok(h) => self.openers.push(h),
            Err(_) => self.load_failed(EngineError::Thread("open")),
        }
    }

    fn internal(&mut self, m: Internal) {
        match m {
            Internal::Opened(g, _) if g != self.load_gen => {}
            Internal::Opened(_, Ok(source)) => self.opened(*source),
            Internal::Opened(_, Err(e)) => self.load_failed(e.into()),
            // Progress belongs to the song being decoded, not to the latest `Load`.
            Internal::Progress(g, p) if self.is_decoding(g) => self.emit(Event::LoadProgress {
                frames: p.frames,
                fraction: p.fraction().map(|f| f as f32),
            }),
            Internal::Progress(..) => {}
        }
    }

    /// True if load `g` opened the current or the pending song.
    fn is_decoding(&self, g: u64) -> bool {
        let pending = self.pending.as_ref().map(|p| &p.song);
        [self.song.as_ref(), pending]
            .into_iter()
            .flatten()
            .any(|s| s.generation == g)
    }

    /// The file is open: decode it in the background. The current song keeps playing
    /// until the first chunk is ready ([`Self::poll_pending`]).
    fn opened(&mut self, source: Source) {
        let info = source.info().clone();
        let generation = self.load_gen;
        let tx = self.internal.clone();
        let job = source.spawn(move |p| {
            let _ = tx.send(Internal::Progress(generation, p));
        });
        let pcm = job.pcm().clone();
        let song = Song {
            generation,
            pcm,
            job: Some(job),
        };
        self.pending = Some(Pending { info, song });
    }

    /// Switch to the pending song once it has decoded audio, or fail the load if its
    /// decode ended with none.
    fn poll_pending(&mut self) {
        let Some(p) = &self.pending else { return };
        let pcm = &p.song.pcm;
        let playable = pcm.frames_ready() > 0 || pcm.is_complete();
        if !playable && !pcm.is_stopped() {
            return;
        }
        let Some(Pending { info, mut song }) = self.pending.take() else {
            return;
        };
        if playable {
            return self.switch(info, song);
        }
        let error = match song.job.take().map(DecodeJob::join) {
            Some(Err(e)) => e.into(),
            _ => EngineError::Thread("decode"),
        };
        self.load_failed(error);
    }

    /// Make `song` current. The old song's decode is cancelled when it is dropped.
    fn switch(&mut self, info: SongInfo, song: Song) {
        self.snap.loading = false;
        if let Err(e) = self.playback.attach(song.pcm.clone()) {
            // `Playback::attach` keeps the old song on failure. The new one may still be
            // decoding (stuck on I/O, even): drop it off this thread.
            self.reaper.bury(song);
            return self.load_failed(e);
        }
        if let Some(old) = self.song.take() {
            self.reaper.bury(old);
        }
        self.stems.clear();
        self.snap.duration = song_length(&song.pcm);
        self.snap.position = Time::ZERO;
        self.last_start = Time::ZERO;
        // Before the song number changes: `set_loop` below publishes the snapshot, and a
        // reader that sees the new number must get the new song from `song_pcm()`.
        self.set_current(Some(song.pcm.clone()));
        self.snap.song += 1;
        // A loop set while it loaded applies now, fitted to its length.
        if self.loops.region.is_some() {
            let r = self.fit(self.loops.region);
            self.set_loop(|l| l.region = r);
        }
        self.song = Some(song);
        // A new song always starts stopped, even when the old one was playing, and
        // `StateChanged(Ready)` is sent even when the old one was `Ready` too.
        self.snap.state = PlayState::Ready;
        self.emit(Event::Loaded { info });
        self.emit_position();
        self.emit(Event::StateChanged(PlayState::Ready));
    }

    /// A load failed. With a song loaded it keeps playing and this is a warning
    /// (`SPEC-PLAY-001` AC4); with none, it is an error.
    fn load_failed(&mut self, e: EngineError) {
        self.snap.loading = false;
        // A loop set for the song that failed does not apply to the one playing.
        self.clear_loop();
        if self.snap.state.has_song() {
            self.emit(Event::Warning(EngineWarning::LoadFailed(e)));
        } else {
            self.emit(Event::Error(e));
            self.set_state(PlayState::Error);
        }
    }

    /// True once the current song's decode thread has exited.
    fn decode_finished(&self) -> bool {
        self.song
            .as_ref()
            .and_then(|s| s.job.as_ref())
            .is_some_and(DecodeJob::is_finished)
    }

    /// Periodic work: decode completion, audio-side events, the snapshot.
    fn tick(&mut self) {
        self.openers.retain(|h| !h.is_finished());
        self.poll_pending();
        let done = self.song.as_mut().and_then(|s| {
            let finished = s.job.as_ref().is_some_and(DecodeJob::is_finished);
            finished.then(|| s.job.take()).flatten()
        });
        if let Some(job) = done {
            self.decoded(job.join());
        }
        while let Some(e) = self.playback.poll_event() {
            self.playback_event(e);
        }
        if self.song.is_some() {
            self.snap.position = self.playback.position();
        }
        // The meter holds peaks and falls at a fixed rate, so a front end polling less
        // often than this still sees them.
        let fall = self.gr_at.elapsed().as_secs_f32() * GR_FALL_DB_PER_S;
        self.gr_at = Instant::now();
        let gr = self.playback.take_gain_reduction_db();
        self.snap.limiter_gr_db = gr.max(self.snap.limiter_gr_db - fall).max(0.0);
        let (sent, at) = self.sent;
        let playing = self.snap.state == PlayState::Playing;
        if playing && self.snap.position != sent && at.elapsed() >= POSITION_EVERY {
            self.emit_position();
        } else {
            self.cell.store(&self.snap);
        }
    }

    fn decoded(&mut self, r: Result<Pcm, DecodeError>) {
        match r {
            Ok(pcm) => {
                self.snap.duration = song_length(&pcm);
                let duration = self.snap.duration.unwrap_or(Time::ZERO);
                self.emit(Event::Decoded { duration });
                self.refit_loop();
            }
            Err(e) if matches!(e.kind, ErrorKind::Cancelled) => {}
            Err(e) => {
                // The song broke partway: the decoded part stays playable.
                let Some(song) = &self.song else { return };
                let pcm = &song.pcm;
                let at = Time::from_secs(pcm.frames_ready() as f64 / f64::from(pcm.sample_rate()));
                self.snap.duration = Some(at);
                let error = e.into();
                self.emit(Event::Warning(EngineWarning::Truncated { at, error }));
                self.refit_loop();
            }
        }
    }

    fn playback_event(&mut self, e: PlaybackEvent) {
        match e {
            PlaybackEvent::Xrun { count } => self.emit(Event::Xrun { count }),
            PlaybackEvent::DeviceChanged => self.emit(Event::DeviceChanged),
            PlaybackEvent::DeviceLost if self.device_lost => {}
            PlaybackEvent::DeviceLost => {
                self.device_lost = true;
                if self.snap.state == PlayState::Playing {
                    self.playback.pause();
                    self.set_state(PlayState::Paused);
                }
                self.emit(Event::DeviceLost);
            }
            PlaybackEvent::EndOfSong | PlaybackEvent::LoopDone
                if self.snap.state == PlayState::Playing =>
            {
                self.playback.pause();
                self.set_state(PlayState::Paused);
                if e == PlaybackEvent::EndOfSong {
                    self.emit(Event::SongEnded);
                }
            }
            PlaybackEvent::EndOfSong | PlaybackEvent::LoopDone => {}
            PlaybackEvent::LoopWrapped { count } => {
                for _ in 0..count {
                    self.passes += 1;
                    self.emit(Event::LoopWrapped { pass: self.passes });
                }
                // The audio side stepped at the wrap; the settings follow as it is heard.
                if let Some((t, passes)) = self.trainer.as_mut() {
                    *passes = passes.saturating_add(count);
                    let (t, passes) = (*t, *passes);
                    if t.speed_after(passes) != self.snap.params.speed {
                        self.set_param(None, |p| p.speed = t.speed_after(passes));
                    }
                    self.emit(Event::Trainer(t.progress(passes, true)));
                }
            }
            // A step rendered before the stop is kept (AC7): the settings follow it.
            PlaybackEvent::TrainerStopped { speed } if self.trainer.is_none() => {
                self.set_param(None, |p| p.speed = speed);
            }
            PlaybackEvent::TrainerStopped { .. } => {}
        }
    }

    fn shutdown(mut self) {
        self.load_gen += 1;
        self.drop_pending();
        self.unload();
        // `open` cannot be cancelled, and a decoder may be stuck in a read. Wait a bounded
        // time for them, so a file that never answers (a FIFO, a hung network mount)
        // cannot hang shutdown; such a thread ends on its own and its result goes nowhere.
        let deadline = Instant::now() + OPENER_WAIT;
        self.reaper.finish(deadline);
        while self.openers.iter().any(|h| !h.is_finished()) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        for h in self.openers.drain(..).filter(JoinHandle::is_finished) {
            let _ = h.join();
        }
        self.snap.loading = false;
        self.cell.store(&self.snap);
    }
}

/// The song length: exact once decoded, the container's figure before.
fn song_length(pcm: &Pcm) -> Option<Time> {
    let frames = pcm.length()?;
    Some(Time::from_secs(
        frames as f64 / f64::from(pcm.sample_rate()),
    ))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::NoAudio;
    use lento_decode::ErrorKind;
    use lento_types::TempoGrid;

    /// A control state machine driven by hand, without its thread.
    struct Rig {
        c: Control<NoAudio>,
        events: Receiver<Event>,
        _internal: Receiver<Internal>,
    }

    fn rig() -> Rig {
        let (tx, events) = crossbeam_channel::unbounded();
        let (int_tx, internal) = crossbeam_channel::unbounded();
        let cell = Arc::new(SnapshotCell::new(&PlayerSnapshot::default()));
        let c = Control::new(
            NoAudio::default(),
            tx,
            int_tx,
            cell,
            PlayerSnapshot::default(),
        );
        Rig {
            c,
            events,
            _internal: internal,
        }
    }

    impl Rig {
        /// Load `path`, delivering the open result by hand, until the song is current.
        fn load_now(&mut self, path: PathBuf) {
            self.c.command(Command::Load { path: path.clone() });
            let source = lento_decode::open(&path).unwrap();
            let g = self.c.load_gen;
            self.c.internal(Internal::Opened(g, Ok(Box::new(source))));
            let deadline = Instant::now() + Duration::from_secs(10);
            while self.c.song.as_ref().is_none_or(|s| s.generation != g) {
                assert!(Instant::now() < deadline, "song never became playable");
                self.c.tick();
            }
            self.events.try_iter().for_each(drop);
        }
    }

    fn progress(frames: u64) -> Progress {
        Progress {
            frames,
            total: Some(100),
        }
    }

    /// Review fix 2: a later `Load` that fails does not mute the current song's progress.
    #[test]
    fn progress_is_tagged_with_the_song_not_the_latest_load() {
        let Some(path) = lento_testkit::fixture("wav16") else {
            return;
        };
        let mut r = rig();
        r.load_now(path);
        let song_gen = r.c.load_gen;
        r.c.command(Command::Load {
            path: "/nonexistent/x.wav".into(),
        });
        r.events.try_iter().for_each(drop);
        r.c.internal(Internal::Progress(song_gen, progress(50)));
        r.c.internal(Internal::Progress(r.c.load_gen, progress(60)));
        r.c.internal(Internal::Progress(song_gen - 1, progress(70)));
        let got: Vec<_> = r.events.try_iter().collect();
        assert!(
            matches!(got[..], [Event::LoadProgress { frames: 50, .. }]),
            "{got:?}"
        );
    }

    /// Review fix 1: a decode that fails partway keeps the decoded part playing.
    #[test]
    fn decode_failure_partway_truncates_the_song() {
        let Some(path) = lento_testkit::fixture("wav16") else {
            return;
        };
        let mut r = rig();
        r.load_now(path.clone());
        r.c.command(Command::Play);
        r.events.try_iter().for_each(drop);
        let pcm = r.c.song.as_ref().unwrap().pcm.clone();
        let kind = ErrorKind::Corrupt("test".into());
        r.c.decoded(Err(DecodeError { path, kind }));
        let got: Vec<_> = r.events.try_iter().collect();
        let at = Time::from_secs(pcm.frames_ready() as f64 / f64::from(pcm.sample_rate()));
        assert!(
            matches!(&got[..], [Event::Warning(EngineWarning::Truncated { at: a, .. })] if *a == at),
            "{got:?}"
        );
        assert_eq!(r.c.snap.state, PlayState::Playing);
        assert_eq!(r.c.snap.duration, Some(at));
        assert!(r.c.song.is_some());
    }

    /// M1-14: the snapshot published with a state change carries the playhead of that
    /// moment, not the one from the last tick (the song end once read 9.9907 s of 10).
    #[test]
    fn a_state_change_publishes_the_current_position() {
        let Some(path) = lento_testkit::fixture("wav16") else {
            return;
        };
        let mut r = rig();
        r.load_now(path);
        r.c.command(Command::Play);
        // The playhead moves on without a tick in between (NoAudio moves it on seek).
        r.c.playback.seek(Time::from_secs(5.0));
        r.c.playback_event(PlaybackEvent::EndOfSong);
        let snap = r.c.cell.load();
        assert_eq!(snap.state, PlayState::Paused);
        assert_eq!(snap.position, Time::from_secs(5.0));
    }

    /// M1-09a review: with the length unknown, a seek beyond what is decoded keeps its
    /// target (the cursor waits for the decoder); it is never clamped to `frames_ready`.
    #[test]
    fn seek_with_unknown_length_is_not_clamped_to_decoded_frames() {
        let Some(path) = lento_testkit::fixture("wav16") else {
            return;
        };
        let mut r = rig();
        r.load_now(path);
        r.c.snap.duration = None;
        r.c.command(Command::Seek {
            pos: Time::from_secs(600.0),
        });
        assert_eq!(r.c.playback.position(), Time::from_secs(600.0));
        r.c.command(Command::Seek {
            pos: Time::from_secs(-1.0),
        });
        assert_eq!(r.c.playback.position(), Time::ZERO);
    }

    /// M7-13c: moving A and B keeps looping off when it was off (and on when it was on).
    #[test]
    fn set_loop_region_keeps_looping_as_it_was() {
        let Some(path) = lento_testkit::fixture("wav16") else {
            return;
        };
        let mut r = rig();
        r.load_now(path);
        let (t, dur) = (Time::from_secs, r.c.snap.duration.unwrap());
        let region = |a, b| lento_types::LoopRegion::new(t(a), t(b), dur).value;
        let last = |r: &mut Rig| {
            r.events
                .try_iter()
                .filter_map(|e| match e {
                    Event::LoopChanged(l) => Some((l.region, l.enabled)),
                    _ => None,
                })
                .last()
        };
        r.c.command(Command::SetLoop(Some(region(0.2, 0.4))));
        r.c.command(Command::SetLooping(false));
        let _ = last(&mut r);
        r.c.command(Command::SetLoopRegion(region(0.25, 0.5)));
        assert_eq!(last(&mut r), Some((Some(region(0.25, 0.5)), false)));
        r.c.command(Command::SetLooping(true));
        r.c.command(Command::SetLoopRegion(region(0.3, 0.5)));
        assert_eq!(last(&mut r), Some((Some(region(0.3, 0.5)), true)));
    }

    /// `SPEC-LOOP-002` AC5, `SPEC-LOOP-001` AC4: passes count from the loop start (not
    /// reset by a nudge); play from A.
    #[test]
    fn loop_passes_and_play_from_a() {
        let Some(path) = lento_testkit::fixture("wav16") else {
            return;
        };
        let mut r = rig();
        r.load_now(path);
        let (t, dur) = (Time::from_secs, r.c.snap.duration.unwrap());
        let region = |b| Some(lento_types::LoopRegion::new(t(0.2), t(b), dur).value);
        let passes = |r: &mut Rig, count: u32| {
            r.c.playback_event(PlaybackEvent::LoopWrapped { count });
            let got = r.events.try_iter().filter_map(|e| match e {
                Event::LoopWrapped { pass } => Some(pass),
                _ => None,
            });
            got.collect::<Vec<_>>()
        };
        r.c.command(Command::PlayFromA);
        assert!(matches!(r.events.try_recv(), Ok(Event::Warning(_))));
        r.c.command(Command::SetLoop(region(0.4)));
        let got: Vec<_> = r.events.try_iter().collect();
        assert!(
            matches!(got[..], [Event::LoopChanged(l)] if l.enabled),
            "{got:?}"
        );
        r.c.command(Command::Play);
        assert_eq!(passes(&mut r, 2), [1, 2]);
        // A nudge goes on counting; turning looping off and on starts again.
        r.c.command(Command::SetLoop(region(0.45)));
        assert_eq!(passes(&mut r, 1), [3]);
        r.c.command(Command::SetLooping(false));
        r.c.command(Command::SetLooping(true));
        assert_eq!(passes(&mut r, 1), [1]);
        r.c.command(Command::Seek { pos: t(0.3) });
        r.c.command(Command::PlayFromA);
        assert_eq!(r.c.playback.position(), t(0.2));
        assert_eq!(passes(&mut r, 1), [1]);
        r.c.command(Command::Seek { pos: t(0.5) });
        r.c.command(Command::PlayFromLastStart);
        assert_eq!(r.c.playback.position(), t(0.2), "the last start was A");
        r.c.command(Command::Pause);
        r.c.command(Command::Seek { pos: t(0.1) });
        r.c.command(Command::PlayFromLastStart);
        let now = (r.c.playback.position(), r.c.snap.state);
        assert_eq!(now, (t(0.2), PlayState::Playing));
        r.c.command(Command::SetLoopCrossfade(50.0));
        let last = r.events.try_iter().last();
        assert!(matches!(last, Some(Event::LoopChanged(l)) if l.crossfade_ms == 20.0));
    }

    /// `SPEC-TRAIN-001` AC2–AC8 as heard: start, passes per step, never past the target,
    /// ramp down, stop and restart, a manual speed stops it.
    #[test]
    fn trainer_steps_every_n_passes_to_the_target() {
        let Some(path) = lento_testkit::fixture("wav16") else {
            return;
        };
        let mut r = rig();
        r.load_now(path);
        let (t, dur) = (Time::from_secs, r.c.snap.duration.unwrap());
        let pct = |p| Speed::from_percent(p).value;
        let wraps = |r: &mut Rig, n| {
            let mut got = vec![];
            for _ in 0..n {
                r.c.playback_event(PlaybackEvent::LoopWrapped { count: 1 });
                got.extend(r.events.try_iter().filter_map(|e| match e {
                    Event::Trainer(p) => Some((p.speed.tenths(), p.pass_in_step)),
                    _ => None,
                }));
            }
            got
        };
        let ex = TrainerSettings::new(pct(60.0), pct(70.0), 5.0, 2);
        r.c.command(Command::StartTrainer(ex));
        assert!(
            matches!(r.events.try_recv(), Ok(Event::Warning(_))),
            "no loop"
        );
        r.c.command(Command::SetLoop(Some(
            LoopRegion::new(t(0.2), t(0.4), dur).value,
        )));
        r.c.command(Command::SetLooping(false));
        r.c.command(Command::StartTrainer(ex));
        let now = (
            r.c.snap.params.speed,
            r.c.snap.state,
            r.c.playback.position(),
            r.c.loops.enabled,
        );
        assert_eq!(now, (pct(60.0), PlayState::Playing, t(0.2), true));
        let started = r
            .events
            .try_iter()
            .filter(|e| matches!(e, Event::Trainer(p) if p.running));
        assert_eq!(started.count(), 1);
        // AC8: passes 1–2 at 60%, 3–4 at 65%, 5 on at 70%.
        let want = [(600, 2), (650, 1), (650, 2), (700, 1), (700, 2), (700, 1)];
        assert_eq!(wraps(&mut r, 6), want);
        assert_eq!(r.c.snap.params.speed, pct(70.0));
        // AC4: down from 80% by 4 points, stopping at 70% (not 68%).
        let down = TrainerSettings::new(pct(80.0), pct(70.0), 4.0, 1);
        r.c.command(Command::StartTrainer(down));
        assert_eq!(r.c.snap.params.speed, pct(80.0), "restart at the start");
        r.events.try_iter().for_each(drop);
        let got: Vec<_> = wraps(&mut r, 4).iter().map(|w| w.0).collect();
        assert_eq!(got, [760, 720, 700, 700]);
        // Stop keeps the speed; a manual speed during a run stops it and stays (AC7).
        r.c.command(Command::StopTrainer);
        assert!(
            r.events
                .try_iter()
                .any(|e| matches!(e, Event::Trainer(p) if !p.running))
        );
        assert!(wraps(&mut r, 2).is_empty());
        r.c.command(Command::StartTrainer(down));
        r.c.command(Command::SetSpeed(0.9));
        assert!(
            r.events
                .try_iter()
                .any(|e| matches!(e, Event::Trainer(p) if !p.running))
        );
        assert!(wraps(&mut r, 2).is_empty());
        assert_eq!(r.c.snap.params.speed, pct(90.0));
        // A step the audio side kept at the stop is adopted, only once stopped.
        r.c.playback_event(PlaybackEvent::TrainerStopped { speed: pct(95.0) });
        assert_eq!(r.c.snap.params.speed, pct(95.0));
        r.c.command(Command::StartTrainer(down));
        r.c.playback_event(PlaybackEvent::TrainerStopped { speed: pct(50.0) });
        assert_eq!(r.c.snap.params.speed, pct(80.0));
    }

    /// Review fixes: `SetLoop` needs a song (or one loading); a region past the song end is
    /// clamped with a warning; `SetLoop(None)` turns looping off; a new `Load` clears the
    /// old loop at once, and a loop set while it loads applies to the new song.
    #[test]
    fn loop_regions_fit_the_song_and_survive_its_load() {
        let Some(path) = lento_testkit::fixture("wav16") else {
            return;
        };
        let t = Time::from_secs;
        let past_end = Some(LoopRegion::new(t(0.1), t(1000.0), t(2000.0)).value);
        let mut r = rig();
        r.c.command(Command::SetLoop(past_end));
        assert!(matches!(
            r.events.try_recv(),
            Ok(Event::Warning(EngineWarning::Rejected { .. }))
        ));
        r.load_now(path.clone());
        let dur = r.c.snap.duration.unwrap();
        r.c.command(Command::SetLoop(past_end));
        let got: Vec<_> = r.events.try_iter().collect();
        assert!(matches!(
            got[..],
            [
                Event::Warning(EngineWarning::Clamped(_)),
                Event::LoopChanged(_)
            ]
        ));
        assert!(
            r.c.loops.region.unwrap().b() <= dur,
            "no looping over silence"
        );
        r.c.command(Command::SetLoop(None));
        assert!(!r.c.loops.enabled);
        // Load the song again; the front end restores a loop before it is ready.
        r.c.command(Command::SetLoop(past_end));
        r.c.command(Command::Load { path: path.clone() });
        assert_eq!(r.c.loops.region, None, "cleared when the load starts");
        r.c.command(Command::SetLoop(past_end));
        r.c.command(Command::SetTempoGrid(Some(
            TempoGrid::new(120.0, t(0.0), 4).value,
        )));
        let source = lento_decode::open(&path).unwrap();
        r.c.internal(Internal::Opened(r.c.load_gen, Ok(Box::new(source))));
        let deadline = Instant::now() + Duration::from_secs(10);
        while r.c.snap.loading {
            assert!(Instant::now() < deadline, "song never became playable");
            r.c.tick();
        }
        let l = r.c.loops;
        assert!(l.enabled && l.grid.is_some());
        assert!(l.region.unwrap().b() <= dur, "fitted to the new song");
    }

    /// Review round 2: a loop set while the song is still decoding (length unknown) is
    /// fitted when decoding finishes.
    #[test]
    fn loop_set_while_decoding_is_fitted_when_the_length_is_known() {
        let Some(path) = lento_testkit::fixture("wav16") else {
            return;
        };
        let t = Time::from_secs;
        let mut r = rig();
        r.load_now(path.clone());
        let dur = r.c.snap.duration.unwrap();
        r.c.snap.duration = None; // as if still decoding
        r.c.command(Command::SetLoop(Some(
            LoopRegion::new(t(0.1), t(1000.0), t(2000.0)).value,
        )));
        assert!(r.c.loops.region.unwrap().b() > dur, "not clamped yet");
        let pcm = lento_decode::open(&path).unwrap().decode(|_| {});
        r.c.decoded(pcm);
        assert!(r.c.loops.region.unwrap().b() <= dur, "fitted once decoded");
        assert!(r.c.loops.enabled);
    }

    /// Pre-roll, gap and count-in commands are clamped with a warning and echoed
    /// by `LoopChanged`; they survive a new `Load` (practice settings, unlike the region
    /// and grid); `PlayFromA` starts at A − pre-roll, clamped to the song start.
    #[test]
    fn pre_roll_gap_and_count_in_commands() {
        let Some(path) = lento_testkit::fixture("wav16") else {
            return;
        };
        let mut r = rig();
        r.load_now(path.clone());
        let last = |r: &mut Rig| -> (usize, LoopSettings) {
            let got: Vec<_> = r.events.try_iter().collect();
            let warned = got
                .iter()
                .filter(|e| matches!(e, Event::Warning(EngineWarning::Clamped(_))))
                .count();
            match got.last() {
                Some(Event::LoopChanged(l)) => (warned, *l),
                other => panic!("no LoopChanged: {other:?}"),
            }
        };
        r.c.command(Command::SetPreRoll {
            secs: 12.0,
            every_pass: true,
        });
        let (w, l) = last(&mut r);
        assert_eq!((w, l.pre_roll, l.pre_roll_every_pass), (1, 10.0, true));
        r.c.command(Command::SetGap(Some(GapLen::Seconds(-1.0))));
        let (w, l) = last(&mut r);
        assert_eq!((w, l.gap), (1, Some(GapLen::Seconds(0.0))));
        r.c.command(Command::SetGap(Some(GapLen::Beats(300.0))));
        assert_eq!(
            last(&mut r),
            (
                1,
                LoopSettings {
                    gap: Some(GapLen::Beats(256.0)),
                    ..l
                }
            )
        );
        r.c.command(Command::SetGap(Some(GapLen::Beats(2.0))));
        assert_eq!(last(&mut r).0, 0);
        r.c.command(Command::SetCountIn {
            beats: 9,
            every_pass: false,
        });
        let (w, l) = last(&mut r);
        assert_eq!((w, l.count_in, l.count_in_every_pass), (1, 8, false));
        r.c.command(Command::SetCountIn {
            beats: 4,
            every_pass: true,
        });
        assert_eq!(last(&mut r).0, 0);
        // Play from A with A − pre-roll before the song start: from 0.
        let (t, dur) = (Time::from_secs, r.c.snap.duration.unwrap());
        r.c.command(Command::SetPreRoll {
            secs: 0.1,
            every_pass: false,
        });
        r.c.command(Command::SetLoop(Some(
            LoopRegion::new(t(0.3), t(0.6), dur).value,
        )));
        r.c.command(Command::PlayFromA);
        assert!((r.c.playback.position().secs() - 0.2).abs() < 1e-9);
        r.c.command(Command::SetPreRoll {
            secs: 1.0,
            every_pass: false,
        });
        r.c.command(Command::PlayFromA);
        assert_eq!(r.c.playback.position(), Time::ZERO);
        // A new song keeps them; the region goes.
        r.load_now(path);
        let l = r.c.loops;
        assert_eq!(l.region, None);
        assert_eq!(
            (l.pre_roll, l.gap, l.count_in),
            (1.0, Some(GapLen::Beats(2.0)), 4)
        );
        assert!(l.count_in_every_pass);
    }
}
