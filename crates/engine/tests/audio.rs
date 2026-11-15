// SPDX-License-Identifier: GPL-3.0-or-later
//! The engine with live audio on the null backend: the playing position stream
//! (`SPEC-PLAY-012`), a quality change while playing (`SPEC-PLAY-040`), and the end of
//! the song (`SPEC-PLAY-010` AC4). Exact positions are tested in `src/audio/tests.rs`.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use crossbeam_channel::Receiver;
use slowdown_audio_out::{ManualClock, NullOutput};
use slowdown_engine::{AudioPlayback, Command, Engine, EngineConfig, Event, PlayState};
use slowdown_types::{Quality, Time};

struct Rig {
    engine: Engine,
    events: Receiver<Event>,
    clock: Arc<ManualClock>,
}

impl Rig {
    fn new() -> Option<Self> {
        let path = slowdown_testkit::fixture("wav16")?;
        let clock = Arc::new(ManualClock::default());
        let pb = AudioPlayback::new(NullOutput::new(clock.clone())).unwrap();
        let (engine, events) = Engine::with_playback(EngineConfig::default(), pb).unwrap();
        let r = Self {
            engine,
            events,
            clock,
        };
        r.engine.send(Command::Load { path });
        r.wait(|e| matches!(e, Event::Decoded { .. }));
        Some(r)
    }

    /// Wait (wall time) for an event matching `f`, returning those before it.
    fn wait(&self, f: impl Fn(&Event) -> bool) -> Vec<Event> {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut seen = Vec::new();
        loop {
            let e = self.events.recv_deadline(deadline).expect("event in time");
            if f(&e) {
                return seen;
            }
            seen.push(e);
        }
    }

    /// Advance the stream clock by `ms` in 10 ms steps, giving the threads wall time.
    fn play_for(&self, ms: u64) {
        for _ in 0..ms / 10 {
            std::thread::sleep(Duration::from_millis(3));
            let step = Duration::from_millis(10);
            self.clock.advance_and_settle(step, step);
        }
    }
}

#[test]
fn playing_streams_positions_and_survives_a_quality_change() {
    let Some(r) = Rig::new() else { return };
    // Give the first stretcher time to warm up before playing.
    std::thread::sleep(Duration::from_millis(1500));
    r.engine.send(Command::Play);
    r.wait(|e| matches!(e, Event::StateChanged(PlayState::Playing)));
    // Under load the first chain may start late in wall time: wait until it is heard.
    let deadline = Instant::now() + Duration::from_secs(20);
    while r.engine.snapshot().position == Time::ZERO {
        assert!(Instant::now() < deadline, "never started");
        r.play_for(10);
    }
    r.play_for(300);
    let pos = r.engine.snapshot().position.secs();
    // The swap must not block the control thread: the change is reported while the
    // clock keeps running (a blocking swap would stall events and positions).
    r.engine.send(Command::SetQuality(Quality::Fast));
    let mut positions = Vec::new();
    let (mut swapped, mut xrun) = (false, false);
    let deadline = Instant::now() + Duration::from_secs(20);
    while !swapped || r.engine.snapshot().position.secs() < pos + 0.1 {
        assert!(Instant::now() < deadline, "swap or progress never happened");
        r.play_for(10);
        for e in r.events.try_iter() {
            match e {
                Event::ParamsChanged(p) if p.quality == Quality::Fast => swapped = true,
                Event::Position { pos } => positions.push(pos.secs()),
                Event::Xrun { .. } => xrun = true,
                _ => {}
            }
        }
    }
    // Positions streamed and never went back; exact values are unit-tested in
    // `src/audio/tests.rs`. Nothing here depends on wall-time counts. A loaded machine
    // can starve the ring: the extrapolated position may then step back a little, by no
    // more than a swap may move the playhead (SPEC-PLAY-040 AC1, 20 ms).
    assert!(!positions.is_empty());
    let back = if xrun { 0.020 } else { 0.0 };
    assert!(
        positions.windows(2).all(|w| w[1] >= w[0] - back),
        "xrun {xrun}: {positions:?}"
    );
}

#[test]
fn the_song_end_pauses_at_the_end() {
    let Some(r) = Rig::new() else { return };
    std::thread::sleep(Duration::from_millis(1500));
    r.engine.send(Command::Seek {
        pos: Time::from_secs(9.8),
    });
    r.engine.send(Command::Play);
    r.wait(|e| matches!(e, Event::StateChanged(PlayState::Playing)));
    // Keep the clock going until the end is heard: under load the first chain may start
    // late in wall time.
    let deadline = Instant::now() + Duration::from_secs(20);
    while r.engine.snapshot().state == PlayState::Playing {
        assert!(Instant::now() < deadline, "never reached the end");
        r.play_for(10);
    }
    let snap = r.engine.snapshot();
    assert_eq!(snap.state, PlayState::Paused);
    assert_eq!(snap.position, Time::from_secs(10.0));
}
