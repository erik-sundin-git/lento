// SPDX-License-Identifier: GPL-3.0-or-later
//! Playback extras (M4-13a) through the engine: rewind on stop (`SPEC-PLAY-010` AC3),
//! `SongEnded` once at the song end (AC4), the loop count pausing at B
//! (`SPEC-LOOP-013` AC2).
#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use lento_audio_out::{ManualClock, NullOutput};
use lento_engine::{
    AudioPlayback, Command, Engine, EngineConfig, EngineWarning, Event, PlayState, Receiver,
};
use lento_types::{LoopRegion, Time};

fn wait(events: &Receiver<Event>, f: impl Fn(&Event) -> bool) -> Vec<Event> {
    let deadline = Instant::now() + Duration::from_secs(20);
    let mut seen = Vec::new();
    loop {
        let e = events.recv_deadline(deadline).expect("event in time");
        if f(&e) {
            return seen;
        }
        seen.push(e);
    }
}

#[test]
fn stop_rewinds_from_the_last_start() {
    let Some(path) = lento_testkit::fixture("wav16") else {
        return;
    };
    let (engine, events) = Engine::new(EngineConfig::default()).unwrap();
    engine.send(Command::Load { path });
    wait(&events, |e| matches!(e, Event::Decoded { .. }));
    engine.send(Command::SetRewindOnStop(120.0));
    let got = wait(&events, |e| matches!(e, Event::ParamsChanged(_)));
    assert!(matches!(
        got[..],
        [Event::Warning(EngineWarning::Clamped(_))]
    ));
    assert_eq!(engine.snapshot().params.rewind_on_stop, 99.0);
    // Play from `start`, move on to `at` (NoAudio moves the playhead only on a seek: as if
    // it had played there), then stop.
    let stop_from = |start: f64, at: f64| {
        let seek = |s: f64| {
            engine.send(Command::Seek {
                pos: Time::from_secs(s),
            })
        };
        seek(start);
        engine.send(Command::Play);
        seek(at);
        engine.send(Command::Stop);
        wait(&events, |e| {
            matches!(e, Event::StateChanged(PlayState::Ready))
        });
        engine.snapshot().position.secs()
    };
    // `SPEC-PLAY-010` AC3: back from where it stopped, not from the last start.
    engine.send(Command::SetRewindOnStop(5.0));
    assert_eq!(stop_from(2.0, 8.0), 3.0);
    assert_eq!(stop_from(1.0, 3.0), 0.0, "clamped at the start");
    engine.send(Command::SetRewindOnStop(0.0));
    assert_eq!(stop_from(4.0, 7.0), 4.0, "off: the last start");
}

struct Live {
    engine: Engine,
    events: Receiver<Event>,
    clock: Arc<ManualClock>,
}

impl Live {
    fn new() -> Option<Self> {
        let path = lento_testkit::fixture("wav16")?;
        let clock = Arc::new(ManualClock::default());
        let pb = AudioPlayback::new(NullOutput::new(clock.clone())).unwrap();
        let (engine, events) = Engine::with_playback(EngineConfig::default(), pb).unwrap();
        engine.send(Command::Load { path });
        wait(&events, |e| matches!(e, Event::Decoded { .. }));
        // The first stretcher warms up before anything plays.
        std::thread::sleep(Duration::from_millis(1500));
        Some(Self {
            engine,
            events,
            clock,
        })
    }

    /// Run the clock until the state is `Paused`, then `extra_ms` more; the events seen.
    fn until_paused(&self, extra_ms: u64) -> Vec<Event> {
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut seen = Vec::new();
        let mut extra: Option<u64> = None;
        while extra != Some(0) {
            assert!(Instant::now() < deadline, "never paused");
            std::thread::sleep(Duration::from_millis(3));
            let step = Duration::from_millis(10);
            self.clock.advance_and_settle(step, step);
            seen.extend(self.events.try_iter());
            let paused = seen
                .iter()
                .any(|e| matches!(e, Event::StateChanged(PlayState::Paused)));
            extra = match extra {
                None if paused => Some(extra_ms / 10),
                other => other.map(|n| n - 1),
            };
        }
        seen
    }
}

fn count(events: &[Event], f: impl Fn(&Event) -> bool) -> usize {
    events.iter().filter(|e| f(e)).count()
}

#[test]
fn the_song_end_sends_song_ended_once() {
    let Some(r) = Live::new() else { return };
    r.engine.send(Command::Seek {
        pos: Time::from_secs(9.8),
    });
    r.engine.send(Command::Play);
    let seen = r.until_paused(200);
    assert_eq!(count(&seen, |e| matches!(e, Event::SongEnded)), 1);
    assert_eq!(r.engine.snapshot().position, Time::from_secs(10.0));
}

#[test]
fn the_loop_count_pauses_exactly_at_b() {
    let Some(r) = Live::new() else { return };
    let t = Time::from_secs;
    let region = LoopRegion::new(t(1.0), t(1.5), t(10.0)).value;
    r.engine.send(Command::SetLoop(Some(region)));
    r.engine.send(Command::SetLoopCount(Some(2)));
    r.engine.send(Command::PlayFromA);
    let seen = r.until_paused(200);
    let wraps = count(&seen, |e| matches!(e, Event::LoopWrapped { .. }));
    assert_eq!(wraps, 1, "two passes: one wrap");
    assert_eq!(count(&seen, |e| matches!(e, Event::SongEnded)), 0);
    let pos = r.engine.snapshot().position.secs();
    assert!((pos - 1.5).abs() < 1e-4, "{pos}");
}
