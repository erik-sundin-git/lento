// SPDX-License-Identifier: GPL-3.0-or-later
//! Shutdown leaves no threads behind. One test in its own binary, so the thread count
//! is not disturbed by other tests. Threads are counted in `/proc/self/task` (Linux).
#![allow(clippy::unwrap_used)]
#![cfg(target_os = "linux")]

mod common;

use std::time::{Duration, Instant};

use lento_engine::{Command, Engine, EngineConfig, Event, PlayState};

fn threads() -> usize {
    std::fs::read_dir("/proc/self/task").unwrap().count()
}

/// Waits for the thread count to settle back to `n` (5 s: parallel test processes load the CPU).
fn settles_to(n: usize) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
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
    let before = threads();

    // 1. A hung `open` (a FIFO nobody writes to) does not hang shutdown: it is waited
    //    for at most 1 s, then left to end on its own once the FIFO is released.
    let fifo = common::make_fifo();
    let (engine, events) = Engine::new(EngineConfig::default()).unwrap();
    engine.send(Command::Load { path: fifo.clone() });
    while !matches!(
        events.recv().unwrap(),
        Event::StateChanged(PlayState::Loading)
    ) {}
    let start = Instant::now();
    drop(engine);
    let took = start.elapsed();
    assert!(took < Duration::from_secs(3), "shutdown took {took:?}");
    while events.recv().is_ok() {}
    common::release_fifo(&fifo);
    assert!(settles_to(before), "threads: {} vs {before}", threads());

    // 2. An explicit `Shutdown` with nothing loaded; later commands are ignored.
    let (engine, events) = Engine::new(EngineConfig::default()).unwrap();
    engine.send(Command::Shutdown);
    engine.send(Command::SetBypass(true));
    while events.recv().is_ok() {}
    assert!(!engine.snapshot().params.bypass);
    drop(engine);
    assert!(settles_to(before), "threads: {} vs {before}", threads());

    // The rest needs a fixture. `fixture` panics if `LENTO_REQUIRE_FIXTURES` is set
    // (CI) and otherwise prints why it skips.
    let Some(path) = common::song() else { return };

    // 3. Dropping the last handle mid-decode, with a clone used on another thread.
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

    // 4. An explicit `Shutdown` while a load is opening; later commands are ignored.
    let (engine, events) = Engine::new(EngineConfig::default()).unwrap();
    engine.send(Command::Load { path });
    engine.send(Command::Shutdown);
    engine.send(Command::Play);
    while events.recv().is_ok() {}
    assert_ne!(engine.snapshot().state, PlayState::Playing);
    drop(engine);
    assert!(settles_to(before), "threads: {} vs {before}", threads());
}
