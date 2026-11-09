// SPDX-License-Identifier: GPL-3.0-or-later
//! Test harness: drives a real [`Engine`] with no audio and reads its events as short
//! strings, so scenarios read like tables.
#![allow(dead_code, clippy::unwrap_used)] // Each test binary uses part of it.

use std::collections::VecDeque;
use std::os::unix::fs::OpenOptionsExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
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
        Event::Error(_) => "Failed".into(),
        other => format!("{other:?}"),
    })
}

/// Playback events a test can inject; shared with [`Scripted`].
pub type Script = Arc<Mutex<VecDeque<PlaybackEvent>>>;

/// A [`Playback`] that remembers the playhead and replays injected events.
#[derive(Debug, Default)]
pub struct Scripted {
    pos: Time,
    script: Script,
}

impl Playback for Scripted {
    fn attach(&mut self, _pcm: Pcm) -> Result<(), EngineError> {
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
    fifos: Vec<PathBuf>,
}

impl Harness {
    pub fn new() -> Self {
        let p = Scripted::default();
        let script = p.script.clone();
        let (engine, events) = Engine::with_playback(EngineConfig::default(), p).unwrap();
        Self {
            engine,
            events,
            script,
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
    pub fn fifo(&mut self) -> PathBuf {
        static N: AtomicU32 = AtomicU32::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("slowdown-engine-{}-{n}.fifo", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let ok = std::process::Command::new("mkfifo").arg(&path).status();
        assert!(ok.unwrap().success(), "mkfifo");
        self.fifos.push(path.clone());
        path
    }

    /// Let every blocked FIFO open finish (it then fails: the FIFO is empty).
    pub fn release_fifos(&mut self) {
        for path in self.fifos.drain(..) {
            let deadline = Instant::now() + Duration::from_secs(2);
            // Opening for write without blocking fails until the reader is waiting.
            while Instant::now() < deadline {
                let w = std::fs::OpenOptions::new()
                    .write(true)
                    .custom_flags(0o4000) // O_NONBLOCK
                    .open(&path);
                if w.is_ok() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(2));
            }
            let _ = std::fs::remove_file(&path);
        }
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
        self.release_fifos();
    }
}
