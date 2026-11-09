// SPDX-License-Identifier: GPL-3.0-or-later
//! Shutdown leaves no threads behind. One test in its own binary, so the thread count
//! is not disturbed by other tests.
#![allow(clippy::unwrap_used)]

use std::time::{Duration, Instant};

use slowdown_engine::{Command, Engine, EngineConfig, Event, PlayState};

fn threads() -> usize {
    std::fs::read_dir("/proc/self/task").unwrap().count()
}

/// Waits briefly for the thread count to settle back to `n`.
fn settles_to(n: usize) -> bool {
    let deadline = Instant::now() + Duration::from_secs(2);
    while threads() != n {
        if Instant::now() > deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    true
}

#[test]
fn shutdown_leaves_no_threads() {
    let Some(path) = slowdown_testkit::fixture("wav16") else {
        return;
    };
    let before = threads();

    // 1. Dropping the last handle mid-decode, with a clone on another thread.
    let (engine, events) = Engine::new(EngineConfig::default()).unwrap();
    engine.send(Command::Load { path: path.clone() });
    while !matches!(events.recv().unwrap(), Event::Loaded { .. }) {}
    let clone = engine.clone();
    std::thread::spawn(move || clone.send(Command::Play))
        .join()
        .unwrap();
    drop(engine);
    assert!(settles_to(before), "threads: {} vs {before}", threads());
    // The event stream ends once the control thread is gone.
    while events.recv().is_ok() {}

    // 2. An explicit `Shutdown` while a load is opening; later commands are ignored.
    let (engine, events) = Engine::new(EngineConfig::default()).unwrap();
    engine.send(Command::Load { path });
    engine.send(Command::Shutdown);
    engine.send(Command::Play);
    while events.recv().is_ok() {}
    assert_ne!(engine.snapshot().state, PlayState::Playing);
    drop(engine);
    assert!(settles_to(before), "threads: {} vs {before}", threads());
}
