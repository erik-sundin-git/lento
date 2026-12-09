// SPDX-License-Identifier: GPL-3.0-or-later
//! Player engine: state machine, command/event bus, real-time threads.
//!
//! Front ends drive an [`Engine`] with [`Command`]s and read [`Event`]s back over
//! channels (`docs/research/t3-a2-architecture.md` §2, §4); calls never block on audio.
//! A control thread owns the state machine:
//!
//! ```text
//! Empty → Loading → Ready ⇄ Playing ⇄ Paused        (any state → Error on a failed load)
//! ```
//!
//! - `Load` is accepted in every state and supersedes a load still opening. A song that is
//!   loaded keeps playing until the new one has decoded audio, and keeps playing if it fails
//!   (`SPEC-PLAY-001` AC4, AC7). A new song starts in `Ready`.
//! - Parameter commands are accepted in every state, stored, and echoed clamped with
//!   [`Event::ParamsChanged`].
//! - Seek works in `Ready`, `Playing` and `Paused`. A command that does not apply is
//!   ignored with [`EngineWarning::Rejected`].
//!
//! The audio side sits behind the [`Playback`] trait: [`AudioPlayback`] plays through an
//! output stream with a render-ahead DSP thread; [`Engine::live`] plays through the system's
//! audio output with it, [`Engine::new`] uses [`NoAudio`] (silent).

mod api;
mod audio;
mod control;
mod effects;
mod playback;
mod probe;
mod reaper;
mod snapshot;
mod stems;

use std::sync::Arc;
use std::thread::JoinHandle;

use crossbeam_channel::Sender;
use lento_audio_out::{AudioOutput, CpalOutput};

/// The event stream's receiving end (unbounded), so front ends need not depend on the
/// channel crate.
pub use crossbeam_channel::Receiver;

pub use api::{
    Command, EngineError, EngineWarning, Event, LoopSettings, Params, PlayState, TrainerProgress,
    TrainerSettings,
};
pub use audio::AudioPlayback;
pub use effects::{
    CLIP_INDICATOR_DB, ChannelMode, EQ_BAND_HZ, EQ_BANDS, EQ_PRESETS, EqPreset, EqSettings,
    MAX_VOLUME_DB, eq_preset,
};
pub use lento_analysis::{PeakPyramid, Peaks};
pub use lento_decode::{DecodeError, DecodeJob, ErrorKind as DecodeErrorKind, Pcm, SongInfo};
pub use lento_dsp::GapLen;
pub use lento_types::StemLevel;
pub use playback::{NoAudio, Playback, PlaybackEvent};
pub use probe::{probe, start_decode};
pub use snapshot::PlayerSnapshot;
pub use stems::StemTracks;

use control::{Control, SongSlot};
use snapshot::SnapshotCell;

/// How an [`Engine`] starts.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct EngineConfig {
    /// The settings before any command (from config or the command line). They are
    /// clamped like the parameter commands.
    pub params: Params,
}

impl EngineConfig {
    /// A config with these starting settings.
    pub fn with_params(params: Params) -> Self {
        Self { params }
    }
}

/// A handle to the engine. Cheap to clone and send to other threads. The engine shuts
/// down when [`Command::Shutdown`] is sent or the last handle is dropped; dropping the
/// last handle waits for its threads to end.
#[derive(Debug, Clone)]
pub struct Engine {
    commands: Sender<Command>,
    cell: Arc<SnapshotCell>,
    song: SongSlot,
    _thread: Arc<ControlThread>,
}

impl Engine {
    /// Start an engine with no audio output yet ([`NoAudio`]). Returns the handle and the
    /// event stream.
    pub fn new(cfg: EngineConfig) -> Result<(Engine, Receiver<Event>), EngineError> {
        Self::with_playback(cfg, NoAudio::default())
    }

    /// Start an engine that plays through the system's audio output (cpal: PipeWire, then
    /// PulseAudio, then ALSA; ADR 0003) on `device`, a device id such as `alsa:default` or a
    /// device's description, or on the default device with `None`.
    ///
    /// Fails with [`EngineError::Output`] if there is no output device, or none or several
    /// with that name (the message lists the ids to choose from). The stream itself opens
    /// when a song is loaded, at the song's rate.
    pub fn live(
        cfg: EngineConfig,
        device: Option<&str>,
    ) -> Result<(Engine, Receiver<Event>), EngineError> {
        Self::live_on(cfg, CpalOutput::default(), device)
    }

    /// [`Engine::live`] on any output backend.
    fn live_on<O>(
        cfg: EngineConfig,
        mut output: O,
        device: Option<&str>,
    ) -> Result<(Engine, Receiver<Event>), EngineError>
    where
        O: AudioOutput + Send + 'static,
        O::Stream: 'static,
    {
        output
            .select_device(device)
            .map_err(|e| EngineError::Output(e.to_string()))?;
        Self::with_playback(cfg, AudioPlayback::new(output)?)
    }

    /// Start an engine that drives `playback`.
    pub fn with_playback<P: Playback>(
        cfg: EngineConfig,
        playback: P,
    ) -> Result<(Engine, Receiver<Event>), EngineError> {
        let (cmd_tx, cmd_rx) = crossbeam_channel::unbounded();
        let (event_tx, event_rx) = crossbeam_channel::unbounded();
        let (int_tx, int_rx) = crossbeam_channel::unbounded();
        let snap = PlayerSnapshot {
            params: clamp_params(cfg.params),
            ..PlayerSnapshot::default()
        };
        let cell = Arc::new(SnapshotCell::new(&snap));
        let control = Control::new(playback, event_tx, int_tx, cell.clone(), snap);
        let song = control.song_slot();
        let handle = std::thread::Builder::new()
            .name("engine-control".into())
            .spawn(move || control.run(cmd_rx, int_rx))
            .map_err(|_| EngineError::Thread("control"))?;
        let thread = ControlThread {
            commands: cmd_tx.clone(),
            handle: Some(handle),
        };
        let engine = Engine {
            commands: cmd_tx,
            cell,
            song,
            _thread: Arc::new(thread),
        };
        Ok((engine, event_rx))
    }

    /// Send a command. Never blocks; ignored once the engine has shut down.
    pub fn send(&self, cmd: Command) {
        let _ = self.commands.send(cmd);
    }

    /// The latest state, read without locks. It retries while the control thread is
    /// writing, with no bound, so it is not for real-time threads: use
    /// [`Engine::try_snapshot`] there.
    pub fn snapshot(&self) -> PlayerSnapshot {
        self.cell.load()
    }

    /// Like [`Engine::snapshot`], but gives up after a few retries, returning `None` if
    /// each one overlapped a write. Its running time is bounded.
    pub fn try_snapshot(&self) -> Option<PlayerSnapshot> {
        self.cell.try_load(SNAPSHOT_ATTEMPTS)
    }

    /// The current song's decoded audio: a read-only shared handle that keeps growing while
    /// the song decodes (waveform drawing, ADR 0004). Set before [`Event::Loaded`] is sent,
    /// `None` after `Unload`; a new song replaces it when it is loaded. Takes a short lock
    /// shared with the control thread: not for real-time threads.
    pub fn song_pcm(&self) -> Option<Pcm> {
        self.song
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }
}

/// Retries of [`Engine::try_snapshot`]. A write takes well under a microsecond.
const SNAPSHOT_ATTEMPTS: u32 = 16;

/// Clamps starting settings the same way the parameter commands do. Speed and pitch
/// types are always in range.
fn clamp_params(p: Params) -> Params {
    let eq = EqSettings {
        bands: p.eq.bands.map(|b| effects::band_db(b).0),
        preamp_db: effects::preamp_db(p.eq.preamp_db).0,
        ..p.eq
    };
    Params {
        volume_db: api::clamp_volume(p.volume_db).0,
        balance: effects::balance(p.balance).0,
        eq,
        ..p
    }
}

/// Joins the control thread when the last [`Engine`] handle goes away.
#[derive(Debug)]
struct ControlThread {
    commands: Sender<Command>,
    handle: Option<JoinHandle<()>>,
}

impl Drop for ControlThread {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Shutdown);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod live_tests {
    use std::time::Duration;

    use lento_audio_out::{ManualClock, NullOutput};

    use super::*;

    fn null(devices: &[&str]) -> NullOutput<ManualClock> {
        NullOutput {
            devices: devices.iter().map(|d| (*d).to_owned()).collect(),
            ..NullOutput::new(Arc::default())
        }
    }

    fn output_error(r: Result<(Engine, Receiver<Event>), EngineError>) -> String {
        match r {
            Err(EngineError::Output(m)) => m,
            Err(e) => panic!("not an output error: {e}"),
            Ok(_) => panic!("started without the device"),
        }
    }

    #[test]
    fn live_starts_on_the_default_or_a_named_device() {
        for device in [None, Some("b")] {
            let cfg = EngineConfig::default();
            let (engine, rx) = Engine::live_on(cfg, null(&["a", "b"]), device).unwrap();
            engine.send(Command::Shutdown);
            // The control thread ends and the event stream disconnects.
            while rx.recv_timeout(Duration::from_secs(5)).is_ok() {}
            assert!(rx.try_recv().is_err());
        }
    }

    #[test]
    fn live_fails_clearly_without_the_device() {
        let cfg = EngineConfig::default;
        let m = output_error(Engine::live_on(cfg(), null(&[]), None));
        assert_eq!(m, "no audio output device available");
        let m = output_error(Engine::live_on(cfg(), null(&[]), Some("a")));
        assert_eq!(m, "no audio output device available");
        let m = output_error(Engine::live_on(cfg(), null(&["a", "b"]), Some("c")));
        assert_eq!(m, "no audio output device named \"c\"; available: a, b");
    }
}
