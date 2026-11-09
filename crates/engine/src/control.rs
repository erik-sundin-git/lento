// SPDX-License-Identifier: GPL-3.0-or-later
//! The control thread: owns the state machine, the settings and the current song.

use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, select};
use slowdown_decode::{DecodeError, DecodeJob, ErrorKind, Pcm, Progress, Source};
use slowdown_types::{Pitch, RangeWarning, Speed, Time};

use crate::api::clamp_volume;
use crate::snapshot::{PlayerSnapshot, SnapshotCell};
use crate::{Command, EngineError, EngineWarning, Event, PlayState, Playback, PlaybackEvent};

/// How often the control thread polls the decoder and the audio side while a song is
/// loaded or loading.
const TICK: Duration = Duration::from_millis(10);

/// How long shutdown waits for `open` threads still running.
const OPENER_WAIT: Duration = Duration::from_secs(1);

/// Messages from the engine's own helper threads.
pub(crate) enum Internal {
    /// `decode::open` finished for load `gen`.
    Opened(u64, Result<Box<Source>, DecodeError>),
    /// Decoding progress for load `gen`.
    Progress(u64, Progress),
}

/// The song being played.
struct Song {
    pcm: Pcm,
    /// The background decode, until it ends.
    job: Option<DecodeJob>,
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
    /// Where the most recent play began (`SPEC-PLAY-010` AC2).
    last_start: Time,
    /// Set by a `DeviceLost`, cleared by the next successful play.
    device_lost: bool,
    /// `open` threads, joined on shutdown.
    openers: Vec<JoinHandle<()>>,
}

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
            last_start: Time::ZERO,
            device_lost: false,
            openers: Vec::new(),
        }
    }

    /// The thread body: runs until `Shutdown` or until every `Engine` handle is gone.
    pub(crate) fn run(mut self, commands: Receiver<Command>, internal: Receiver<Internal>) {
        self.playback.set_params(&self.snap.params);
        loop {
            let busy = self.snap.loading || self.song.is_some();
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

    fn set_state(&mut self, s: PlayState) {
        if self.snap.state != s {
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
                self.snap.loading = false;
                self.unload();
                self.set_state(PlayState::Empty);
            }
            (Command::Play | Command::TogglePlay, Ready | Paused) => self.play(),
            (Command::Pause | Command::TogglePlay, Playing) => {
                self.playback.pause();
                self.set_state(Paused);
            }
            (Command::Stop, Playing | Paused) => {
                self.playback.pause();
                self.seek(self.last_start);
                self.set_state(Ready);
            }
            (Command::Seek { pos }, Ready | Playing | Paused) => self.seek(*pos),
            (Command::Nudge { delta }, Ready | Playing | Paused) => {
                let pos = self.playback.position().secs() + delta;
                self.seek(Time::from_secs(pos));
            }
            (Command::SetSpeed(r), _) => {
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
            _ => self.reject(&c),
        }
    }

    fn set_param(&mut self, warning: Option<RangeWarning>, f: impl FnOnce(&mut crate::Params)) {
        f(&mut self.snap.params);
        self.playback.set_params(&self.snap.params);
        if let Some(w) = warning {
            self.emit(Event::Warning(EngineWarning::Clamped(w)));
        }
        self.emit(Event::ParamsChanged(self.snap.params));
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

    /// Seek to `pos` clamped to the song (`SPEC-PLAY-011` AC4).
    fn seek(&mut self, pos: Time) {
        let ready = self.song.as_ref().map_or(0.0, |s| s.pcm.duration_secs());
        let end = self.snap.duration.map_or(ready, Time::secs);
        let secs = pos.secs();
        let secs = if secs.is_nan() {
            0.0
        } else {
            secs.clamp(0.0, end)
        };
        let pos = Time::from_secs(secs);
        self.playback.seek(pos);
        self.snap.position = pos;
        self.emit(Event::Position { pos });
    }

    fn unload(&mut self) {
        if self.song.take().is_some() {
            self.playback.detach();
        }
        self.snap.duration = None;
        self.snap.position = Time::ZERO;
        self.last_start = Time::ZERO;
    }

    /// Start opening `path` on a helper thread. Any earlier load still opening is
    /// superseded: its result carries an old generation and is dropped.
    fn load(&mut self, path: PathBuf) {
        self.load_gen += 1;
        let generation = self.load_gen;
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
                    slowdown_decode::open(&path).map(Box::new),
                ));
            });
        match spawned {
            Ok(h) => self.openers.push(h),
            Err(_) => self.load_failed(EngineError::Thread("open")),
        }
    }

    fn internal(&mut self, m: Internal) {
        match m {
            Internal::Opened(g, _) | Internal::Progress(g, _) if g != self.load_gen => {}
            Internal::Opened(_, Ok(source)) => self.opened(*source),
            Internal::Opened(_, Err(e)) => self.load_failed(e.into()),
            Internal::Progress(_, p) => self.emit(Event::LoadProgress {
                frames: p.frames,
                fraction: p.fraction().map(|f| f as f32),
            }),
        }
    }

    fn opened(&mut self, source: Source) {
        self.snap.loading = false;
        let info = source.info().clone();
        let generation = self.load_gen;
        let tx = self.internal.clone();
        let job = source.spawn(move |p| {
            let _ = tx.send(Internal::Progress(generation, p));
        });
        let pcm = job.pcm().clone();
        // Replacing the old song cancels its decode (dropping a job joins its thread).
        self.unload();
        if let Err(e) = self.playback.attach(pcm.clone()) {
            self.emit(Event::Error(e));
            return self.set_state(PlayState::Error);
        }
        self.snap.duration = song_length(&pcm);
        self.snap.song += 1;
        self.song = Some(Song {
            pcm,
            job: Some(job),
        });
        // A new song always starts stopped, even when the old one was playing, and
        // `StateChanged(Ready)` is sent even when the old one was `Ready` too.
        self.snap.state = PlayState::Ready;
        self.emit(Event::Loaded { info });
        self.emit(Event::Position { pos: Time::ZERO });
        self.emit(Event::StateChanged(PlayState::Ready));
    }

    /// A load failed. A song still loaded keeps its state (`SPEC-PLAY-001` AC4).
    fn load_failed(&mut self, e: EngineError) {
        self.snap.loading = false;
        self.emit(Event::Error(e));
        if !self.snap.state.has_song() {
            self.set_state(PlayState::Error);
        }
    }

    /// Periodic work: decode completion, audio-side events, the snapshot.
    fn tick(&mut self) {
        self.openers.retain(|h| !h.is_finished());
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
        self.cell.store(&self.snap);
    }

    fn decoded(&mut self, r: Result<Pcm, DecodeError>) {
        match r {
            Ok(pcm) => {
                self.snap.duration = song_length(&pcm);
                let duration = self.snap.duration.unwrap_or(Time::ZERO);
                self.emit(Event::Decoded { duration });
            }
            Err(e) if matches!(e.kind, ErrorKind::Cancelled) => {}
            Err(e) => {
                // The song broke while decoding: drop it.
                self.unload();
                self.emit(Event::Error(e.into()));
                self.set_state(PlayState::Error);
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
            PlaybackEvent::EndOfSong if self.snap.state == PlayState::Playing => {
                self.playback.pause();
                self.set_state(PlayState::Paused);
            }
            PlaybackEvent::EndOfSong => {}
        }
    }

    fn shutdown(mut self) {
        self.load_gen += 1;
        self.unload();
        // `open` cannot be cancelled. Wait a bounded time for it, so a file that never
        // answers (a FIFO, a hung network mount) cannot hang shutdown; such a thread ends
        // on its own and its result goes nowhere.
        let deadline = std::time::Instant::now() + OPENER_WAIT;
        while self.openers.iter().any(|h| !h.is_finished()) && std::time::Instant::now() < deadline
        {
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
