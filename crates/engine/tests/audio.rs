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
    // A blocking swap would hold the control thread for a whole build (≈ 0.4 s debug).
    let t = Instant::now();
    r.engine.send(Command::SetQuality(Quality::Fast));
    r.wait(|e| matches!(e, Event::ParamsChanged(p) if p.quality == Quality::Fast));
    let took = t.elapsed();
    assert!(took < Duration::from_millis(250), "{took:?}");
    r.play_for(500);
    let positions: Vec<f64> = r
        .events
        .try_iter()
        .filter_map(|e| match e {
            Event::Position { pos } => Some(pos.secs()),
            _ => None,
        })
        .collect();
    // ≥ 30 Hz of wall time while the clock moved (10 ms steps, ≥ 3 ms apart).
    assert!(positions.len() >= 5, "{positions:?}");
    // Loose: wall-time scheduling may starve the ring and the snapshot lags up to one
    // 10 ms tick; exact positions are unit-tested in `src/audio/tests.rs`.
    let moved = r.engine.snapshot().position.secs() - pos;
    assert!((0.05..=0.55).contains(&moved), "{moved}");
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
