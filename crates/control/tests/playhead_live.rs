// SPDX-License-Identifier: GPL-3.0-or-later
//! `PlayheadEstimator` against a live engine on the null backend and a manual clock
//! (`SPEC-PLAY-012`, `SPEC-GUI-002` AC6). The stream clock only moves when the test moves
//! it, so thread scheduling and CPU load cannot change what the engine reports; wall time
//! is used only to let the engine's control thread publish a snapshot. A loaded machine can
//! still starve the DSP thread so the render-ahead ring runs dry; the engine reports that as
//! `Event::Xrun`, and the test then restarts its measurement instead of failing.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use slowdown_audio_out::{ManualClock, NullOutput};
use slowdown_control::PlayheadEstimator;
use slowdown_engine::{AudioPlayback, Command, Engine, EngineConfig, Event, PlayState, Receiver};

const FRAME: Duration = Duration::from_nanos(16_666_667); // 60 Hz

struct Rig {
    engine: Engine,
    events: Receiver<Event>,
    clock: Arc<ManualClock>,
    t0: Instant,
}

impl Rig {
    fn new() -> Option<Self> {
        let path = slowdown_testkit::fixture("wav16")?;
        let clock = Arc::new(ManualClock::default());
        let pb = AudioPlayback::new(NullOutput::new(clock.clone())).unwrap();
        let (engine, events) = Engine::with_playback(EngineConfig::default(), pb).unwrap();
        engine.send(Command::Load { path });
        let end = Instant::now() + Duration::from_secs(10);
        while !matches!(events.recv_deadline(end).unwrap(), Event::Decoded { .. }) {}
        Some(Self {
            engine,
            events,
            clock,
            t0: Instant::now(),
        })
    }

    /// The stream clock as an `Instant`, so the estimator sees the manual time.
    fn now(&self) -> Instant {
        self.t0 + Duration::from_nanos(slowdown_audio_out::Clock::now_ns(&*self.clock))
    }

    /// One 60 Hz frame later: moves the clock, then waits until the engine has published a
    /// snapshot for it (two reads 15 ms apart agree, it is playing and it is past `after`, so a
    /// control thread starved by CPU load cannot make a stale position look current).
    ///
    /// The flag is true if the frame was disturbed: the engine reported an xrun, or the
    /// position stalled (a dry ring) and the clock had to move on by more frames.
    fn frame(&self, after: f64) -> (slowdown_engine::PlayerSnapshot, bool) {
        std::thread::sleep(Duration::from_millis(15)); // lets the DSP thread refill the ring
        self.clock.advance_and_settle(FRAME, FRAME);
        let mut disturbed = false;
        let end = Instant::now() + Duration::from_secs(10);
        let mut next_push = Instant::now() + Duration::from_millis(500);
        loop {
            let a = self.engine.snapshot();
            std::thread::sleep(Duration::from_millis(15));
            let b = self.engine.snapshot();
            disturbed |= self.xrun();
            if a.position == b.position
                && b.state == PlayState::Playing
                && b.position.secs() > after
            {
                return (b, disturbed);
            }
            if Instant::now() > next_push {
                // Stalled: only more stream time lets the output take the next block.
                self.clock.advance_and_settle(FRAME, FRAME);
                disturbed = true;
                next_push = Instant::now() + Duration::from_millis(500);
            }
            assert!(
                Instant::now() < end,
                "no stable snapshot: after {after}, now {:?} {:?}",
                b.position,
                b.state
            );
        }
    }

    /// True if the engine has reported an xrun since the last call.
    fn xrun(&self) -> bool {
        self.events
            .try_iter()
            .fold(false, |x, e| x | matches!(e, Event::Xrun { .. }))
    }
}

fn run(speed: f64) {
    let Some(rig) = Rig::new() else { return };
    rig.engine.send(Command::SetSpeed(speed));
    rig.engine.send(Command::Seek {
        pos: slowdown_types::Time::from_secs(1.0),
    });
    rig.engine.send(Command::Play);
    // Start-up reports the seek target until the first block is heard: run until it moves.
    let mut p = 1.0;
    for _ in 0..60 {
        p = rig.frame(f64::NEG_INFINITY).0.position.secs();
        if p > 1.05 {
            break;
        }
    }
    assert!(p > 1.05, "playback never started");
    // The 10 s fixture leaves room for a few restarts of the 1.2 s window.
    for _ in 0..4 {
        if measure(&rig, speed, p).is_some() {
            return;
        }
        p = rig.engine.snapshot().position.secs();
    }
    panic!("speed {speed}: every measurement window had an xrun");
}

/// 72 frames (1.2 s) of the estimator against the engine. `None` if a frame was disturbed
/// by an xrun: the engine's position then legitimately stalls or jumps.
fn measure(rig: &Rig, speed: f64, mut p: f64) -> Option<()> {
    let mut est = PlayheadEstimator::new(rig.now());
    let (mut worst, mut jitter, mut last_est) = (0.0f64, 0.0f64, 0.0);
    for i in 0..72 {
        let (snap, disturbed) = rig.frame(p);
        if disturbed {
            eprintln!("speed {speed}: xrun at frame {i}, restarting the window");
            return None;
        }
        let (now, prev) = (rig.now(), p);
        p = snap.position.secs();
        // The estimator sees a snapshot only every 6th frame (10 Hz): in between it extrapolates.
        if i % 6 == 0 {
            est.feed(p, snap.state, snap.params.speed.ratio(), None, now);
        }
        let e = est.at(now);
        worst = worst.max((e - p).abs());
        assert!(e >= last_est, "the line went back: {e} < {last_est}");
        last_est = e;
        if i > 0 {
            jitter = jitter.max(((p - prev) - FRAME.as_secs_f64() * speed).abs());
        }
    }
    eprintln!(
        "speed {speed}: max estimate error {worst:.6} s, max frame-to-frame jitter {jitter:.6} s"
    );
    assert!(worst < 0.005, "estimate off by {worst} s");
    Some(())
}

#[test]
fn estimate_follows_the_engine_within_5_ms_at_60_hz() {
    run(1.0);
    run(0.75);
}
