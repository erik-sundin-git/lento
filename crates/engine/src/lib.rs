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
//! output stream with a render-ahead DSP thread; [`Engine::new`] uses [`NoAudio`] (silent).

mod api;
mod audio;
mod control;
mod playback;
mod probe;
mod reaper;
mod snapshot;

use std::sync::Arc;
use std::thread::JoinHandle;

use crossbeam_channel::{Receiver, Sender};

pub use api::{
    Command, EngineError, EngineWarning, Event, LoopSettings, Params, PlayState, TrainerProgress,
    TrainerSettings,
};
pub use audio::AudioPlayback;
pub use playback::{NoAudio, Playback, PlaybackEvent};
pub use probe::{probe, start_decode};
pub use slowdown_analysis::Peaks;
pub use slowdown_decode::{DecodeError, DecodeJob, ErrorKind as DecodeErrorKind, SongInfo};
pub use slowdown_dsp::GapLen;
pub use snapshot::PlayerSnapshot;

use control::Control;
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
    _thread: Arc<ControlThread>,
}

impl Engine {
    /// Start an engine with no audio output yet ([`NoAudio`]). Returns the handle and the
    /// event stream.
    pub fn new(cfg: EngineConfig) -> Result<(Engine, Receiver<Event>), EngineError> {
        Self::with_playback(cfg, NoAudio::default())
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
}

/// Retries of [`Engine::try_snapshot`]. A write takes well under a microsecond.
const SNAPSHOT_ATTEMPTS: u32 = 16;

/// Clamps starting settings the same way the parameter commands do. Speed and pitch
/// types are always in range; only the volume needs it.
fn clamp_params(p: Params) -> Params {
    Params {
        volume_db: api::clamp_volume(p.volume_db).0,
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
