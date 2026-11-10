// SPDX-License-Identifier: GPL-3.0-or-later
//! Test harness: drives a real [`Engine`] with no audio and reads its events as short
//! strings, so scenarios read like tables.
#![allow(dead_code, clippy::unwrap_used)] // Each test binary uses part of it.

use std::collections::VecDeque;
#[cfg(unix)]
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use slowdown_decode::Pcm;
use slowdown_engine::{
    Command, Engine, EngineConfig, EngineError, EngineWarning, Event, Params, PlayState, Playback,
    PlaybackEvent,
};
use slowdown_types::Time;

const TIMEOUT: Duration = Duration::from_secs(10);
/// How long to watch for unexpected extra events after the expected ones.
const QUIET: Duration = Duration::from_millis(20);

/// The fixture used for loads: 10 s of 16-bit WAV.
pub fn song() -> Option<PathBuf> {
    slowdown_testkit::fixture("wav16")
}

/// A short, comparable name for an event; `None` for decode progress, which arrives
/// asynchronously and is tested on its own.
pub fn name(e: &Event) -> Option<String> {
    Some(match e {
        Event::StateChanged(s) => format!("{s:?}"),
        Event::LoadStarted { .. } => "LoadStarted".into(),
        Event::Loaded { .. } => "Loaded".into(),
        Event::LoadProgress { .. } | Event::Decoded { .. } => return None,
        Event::Position { pos } => format!("Position {pos}"),
        Event::ParamsChanged(_) => "Params".into(),
        Event::Warning(EngineWarning::Rejected { command, .. }) => format!("Rejected {command}"),
        Event::Warning(EngineWarning::Clamped(w)) => format!("Clamped {}", w.what),
        Event::Warning(EngineWarning::LoadFailed(_)) => "LoadFailed".into(),
        Event::Warning(EngineWarning::Truncated { at, .. }) => format!("Truncated {at}"),
        Event::Error(_) => "Failed".into(),
        other => format!("{other:?}"),
    })
}

/// Playback events a test can inject; shared with [`Scripted`].
pub type Script = Arc<Mutex<VecDeque<PlaybackEvent>>>;

/// A [`Playback`] that remembers the playhead, replays injected events, and can be told
/// to fail `attach`.
#[derive(Debug, Default)]
pub struct Scripted {
    pos: Time,
    script: Script,
    fail_attach: Arc<AtomicBool>,
    wants_poll: Arc<AtomicBool>,
}

impl Playback for Scripted {
    fn wants_poll(&self) -> bool {
        self.wants_poll.load(Ordering::Relaxed)
    }
    fn attach(&mut self, _pcm: Pcm) -> Result<(), EngineError> {
        if self.fail_attach.load(Ordering::Relaxed) {
            // Like a device open that times out: the decoder has meanwhile read all it was
            // given (a test can leave it blocked on I/O).
            std::thread::sleep(std::time::Duration::from_millis(100));
            // The contract: on failure the old song stays attached, playhead and all.
            return Err(EngineError::Output("test: attach fails".into()));
        }
        self.pos = Time::ZERO;
        Ok(())
    }
    fn detach(&mut self) {}
    fn play(&mut self) -> Result<(), EngineError> {
        Ok(())
    }
    fn pause(&mut self) {}
    fn seek(&mut self, pos: Time) {
        self.pos = pos;
    }
    fn set_params(&mut self, _: &Params) {}
    fn position(&self) -> Time {
        self.pos
    }
    fn poll_event(&mut self) -> Option<PlaybackEvent> {
        self.script.lock().unwrap().pop_front()
    }
}

/// An engine, its events, and FIFOs to release on drop.
pub struct Harness {
    pub engine: Engine,
    pub events: Receiver<Event>,
    pub script: Script,
    /// Makes the next `attach` calls fail while set.
    pub fail_attach: Arc<AtomicBool>,
    /// What [`Playback::wants_poll`] answers (an output stream open with no song).
    pub wants_poll: Arc<AtomicBool>,
    fifos: Vec<PathBuf>,
}

impl Harness {
    pub fn new() -> Self {
        let p = Scripted::default();
        let script = p.script.clone();
        let fail_attach = p.fail_attach.clone();
        let wants_poll = p.wants_poll.clone();
        let (engine, events) = Engine::with_playback(EngineConfig::default(), p).unwrap();
        Self {
            engine,
            events,
            script,
            fail_attach,
            wants_poll,
            fifos: Vec::new(),
        }
    }

    /// The next named event.
    pub fn next(&self) -> String {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let e = self
                .events
                .recv_deadline(deadline)
                .expect("an event in time");
            if let Some(n) = name(&e) {
                return n;
            }
        }
    }

    /// Send `cmd`, read `n` named events, and check nothing else follows at once.
    pub fn run(&self, cmd: Command, n: usize) -> Vec<String> {
        self.engine.send(cmd);
        let got: Vec<String> = (0..n).map(|_| self.next()).collect();
        let extra = std::iter::from_fn(|| self.events.recv_timeout(QUIET).ok())
            .filter_map(|e| name(&e))
            .collect::<Vec<_>>();
        assert!(extra.is_empty(), "after {got:?}, unexpected {extra:?}");
        got
    }

    /// Send `cmd` and read named events up to and including one equal to `last`.
    pub fn run_until(&self, cmd: Command, last: &str) -> Vec<String> {
        self.engine.send(cmd);
        let mut got = Vec::new();
        while got.last().is_none_or(|l| l != last) {
            got.push(self.next());
        }
        got
    }

    /// Wait until the current song is fully decoded, dropping events on the way.
    pub fn wait_decoded(&self) {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            let e = self
                .events
                .recv_deadline(deadline)
                .expect("decoded in time");
            if matches!(e, Event::Decoded { .. }) {
                return;
            }
        }
    }

    /// Load the fixture and wait until it is `Ready` and fully decoded.
    pub fn load_song(&self) {
        self.run_until(
            Command::Load {
                path: song().unwrap(),
            },
            "Ready",
        );
        self.wait_decoded();
    }

    /// A FIFO: opening it blocks until [`Harness::release_fifos`], so a load of it stays
    /// in flight as long as the test wants.
    #[cfg(unix)]
    pub fn fifo(&mut self) -> PathBuf {
        let path = make_fifo();
        self.fifos.push(path.clone());
        path
    }

    /// Let every blocked FIFO open finish (it then fails: the FIFO is empty).
    #[cfg(unix)]
    pub fn release_fifos(&mut self) {
        self.fifos.drain(..).for_each(|p| release_fifo(&p));
    }

    pub fn state(&self) -> PlayState {
        self.engine.snapshot().state
    }

    /// Wait until the snapshot shows `s` (it is refreshed after every message).
    pub fn wait_state(&self, s: PlayState) {
        let deadline = Instant::now() + TIMEOUT;
        while self.state() != s {
            assert!(
                Instant::now() < deadline,
                "state {s:?}, have {:?}",
                self.state()
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        #[cfg(unix)]
        self.release_fifos();
    }
}

/// A new FIFO in the temp directory. Opening it for reading blocks until a writer opens it.
#[cfg(unix)]
pub fn make_fifo() -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let n = N.fetch_add(1, Ordering::Relaxed);
    let name = format!("slowdown-engine-{}-{n}.fifo", std::process::id());
    let path = std::env::temp_dir().join(name);
    let _ = std::fs::remove_file(&path);
    let ok = std::process::Command::new("mkfifo").arg(&path).status();
    assert!(ok.unwrap().success(), "mkfifo");
    path
}

/// Unblock a reader waiting on `path` (it then reads end-of-file), and delete the FIFO.
#[cfg(unix)]
pub fn release_fifo(path: &std::path::Path) {
    let deadline = Instant::now() + Duration::from_secs(2);
    // Opening for write without blocking fails until a reader is waiting.
    while Instant::now() < deadline {
        let w = std::fs::OpenOptions::new()
            .write(true)
            .custom_flags(0o4000) // O_NONBLOCK
            .open(path);
        if w.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    let _ = std::fs::remove_file(path);
}
