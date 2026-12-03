// SPDX-License-Identifier: GPL-3.0-or-later
//! `AudioPlayback` with its threads on the null backend and a manual clock: positions
//! (`SPEC-PLAY-010/011/012`), quality swaps (`SPEC-PLAY-040`) and device loss.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use lento_audio_out::{AudioOutput, Clock, ManualClock, NullOutput};
use lento_decode::Pcm;
use lento_types::{LoopRegion, Quality, Speed};

use super::rt_tests::{LATENCY_MS, LOOKAHEAD_MS, MS, PERIOD_NS, key, looped, params, song};
use super::worker;
use super::*;
struct Rig {
    pb: AudioPlayback<NullOutput<ManualClock>>,
    clock: Arc<ManualClock>,
    events: Vec<PlaybackEvent>,
}

impl Rig {
    fn new(pcm: Pcm, p: &Params) -> Self {
        let clock = Arc::new(ManualClock::default());
        let mut pb = AudioPlayback::new(NullOutput::new(clock.clone())).unwrap();
        pb.set_params(p);
        pb.attach(pcm).unwrap();
        let mut r = Self {
            pb,
            clock,
            events: Vec::new(),
        };
        r.settle();
        r
    }

    fn session(&self) -> &Session<lento_audio_out::NullStream<ManualClock>> {
        self.pb.session.as_ref().unwrap()
    }

    /// Wait (wall time) until every seek and swap is sent, spares are built, and the DSP
    /// thread has filled the ring.
    fn settle(&mut self) {
        let e = settle(&mut self.pb);
        self.events.extend(e);
    }

    /// Advance the stream clock to `ms`, in callback-sized steps with the ring full.
    fn run_to(&mut self, ms: f64) {
        let until = (ms * 1e6) as u64;
        while self.clock.now_ns() < until {
            self.settle();
            let step = (until - self.clock.now_ns()).min(10 * MS);
            self.clock
                .advance_and_settle(Duration::from_nanos(step), Duration::from_nanos(step));
        }
        self.settle();
    }

    fn pos_ms(&self) -> f64 {
        self.pb.position().secs() * 1e3
    }
}

/// Wait (wall time) until every seek and swap of `pb` is sent, its spares are built, and
/// the DSP thread has filled the ring (or played the song to its end). Returns the events
/// polled meanwhile. With the stream clock moved only after this, what the callback plays
/// does not depend on thread timing (M1-14).
pub(super) fn settle<O>(pb: &mut AudioPlayback<O>) -> Vec<PlaybackEvent>
where
    O: AudioOutput + Send + 'static,
    O::Stream: 'static,
{
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut events = Vec::new();
    loop {
        while let Some(e) = pb.poll_event() {
            events.push(e);
        }
        let s = pb.session.as_ref().unwrap();
        if !s.seek_pending && !s.swap_pending && pb.in_flight.is_empty() {
            break;
        }
        assert!(Instant::now() < deadline, "never settled");
        std::thread::sleep(Duration::from_millis(1));
    }
    let idle = &pb.session.as_ref().unwrap().shared.idle;
    let start = idle.load(Ordering::Acquire);
    // Two idle waits: at least one whole step found nothing to do after `start`.
    while idle.load(Ordering::Acquire) < start + 2 {
        assert!(Instant::now() < deadline, "the DSP thread never caught up");
        std::thread::sleep(Duration::from_millis(1));
    }
    events
}

/// How often the ring of `pb` ran dry while audio played.
pub(super) fn underruns<O: AudioOutput>(pb: &AudioPlayback<O>) -> u64 {
    let s = pb.session.as_ref().unwrap();
    s.shared.underruns.load(Ordering::Relaxed)
}

/// The first callback after `t_ms` (callbacks run every period from time 0).
fn next_callback_ms(t_ms: f64) -> f64 {
    let t = (t_ms * 1e6) as u64;
    ((t / PERIOD_NS + 1) * PERIOD_NS) as f64 / 1e6
}

/// Where the listener is at `now_ms` after `play` at `play_ms` from `from_ms` of the
/// song: the first new frame is written at the next callback and reaches the DAC one
/// latency and the limiter's look-ahead later.
fn expected_ms(now_ms: f64, play_ms: f64, from_ms: f64, speed: f64) -> f64 {
    let heard_from = next_callback_ms(play_ms) + LATENCY_MS + LOOKAHEAD_MS;
    from_ms + (now_ms - heard_from).max(0.0) * speed
}

fn assert_near(got: f64, want: f64, tol: f64) {
    assert!(
        (got - want).abs() <= tol,
        "got {got:.3} ms, want {want:.3} ms"
    );
}

/// `SPEC-PLAY-010` AC1, `SPEC-PLAY-012`: play, pause and resume positions within 1 ms.
#[test]
fn play_pause_resume_positions_within_1_ms() {
    let Some(pcm) = song() else { return };
    for speed in [1.0, 0.7] {
        let mut r = Rig::new(pcm.clone(), &params(speed * 100.0));
        r.run_to(10.0);
        r.pb.play().unwrap();
        assert_eq!(r.pos_ms(), 0.0);
        r.run_to(500.0);
        let want = expected_ms(500.0, 10.0, 0.0, speed);
        assert_near(r.pos_ms(), want, 1.0);
        r.pb.pause();
        let paused = r.pos_ms();
        assert_near(paused, want, 1.0);
        r.run_to(700.0);
        assert_eq!(r.pos_ms(), paused, "the playhead holds while paused");
        r.pb.play().unwrap();
        assert_near(r.pos_ms(), paused, 0.05);
        r.run_to(1200.0);
        assert_near(r.pos_ms(), expected_ms(1200.0, 700.0, paused, speed), 1.0);
    }
}

/// `SPEC-PLAY-011`: a seek while playing continues from the target; while paused, play
/// starts there. Within 1 ms.
#[test]
fn seek_positions_within_1_ms() {
    let Some(pcm) = song() else { return };
    let speed = 0.7;
    let mut r = Rig::new(pcm, &params(70.0));
    r.pb.seek(Time::from_secs(2.0));
    r.run_to(50.0);
    assert_eq!(r.pos_ms(), 2000.0);
    r.pb.play().unwrap();
    r.run_to(400.0);
    assert_near(r.pos_ms(), expected_ms(400.0, 50.0, 2000.0, speed), 1.0);
    r.pb.seek(Time::from_secs(5.0));
    assert_eq!(r.pos_ms(), 5000.0, "the target until new audio is heard");
    r.settle();
    r.run_to(800.0);
    // The callback after the seek fades out the old audio (5 ms) and goes on with the new,
    // which the DSP thread has queued behind it.
    let heard_from = next_callback_ms(400.0) + 5.0 + LATENCY_MS + LOOKAHEAD_MS;
    assert_near(r.pos_ms(), 5000.0 + (800.0 - heard_from) * speed, 1.0);
}

/// `SPEC-PLAY-040`: a quality change does not block the control thread (it only asks
/// for a stretcher), and swapping it in moves the playhead by less than 20 ms (AC1).
///
/// The "does not block" part compares wall times, which a preempted test thread can
/// spoil on a loaded machine; a blocking `set_params` would be slow every time, so the
/// scenario gets three attempts.
#[test]
fn quality_swap_does_not_block_or_move_the_playhead() {
    let Some(pcm) = song() else { return };
    let mut times = Vec::new();
    for _ in 0..3 {
        let (call_ms, build_ms) = quality_swap(pcm.clone());
        eprintln!(
            "set_params(quality) took {call_ms:.2} ms; a warmed build takes {build_ms:.1} ms"
        );
        if call_ms < build_ms / 2.0 {
            return;
        }
        times.push((call_ms, build_ms));
    }
    panic!("set_params blocked in every attempt (call ms, build ms): {times:?}");
}

/// One quality swap while playing; returns how long `set_params` took and how long a
/// stretcher build takes.
fn quality_swap(pcm: Pcm) -> (f64, f64) {
    let t = Instant::now();
    let built = worker::build(key(Quality::Fast)).unwrap();
    let build_ms = t.elapsed().as_secs_f64() * 1e3;
    drop(built);
    let mut r = Rig::new(pcm, &params(70.0));
    r.run_to(10.0);
    r.pb.play().unwrap();
    r.run_to(300.0);
    let t = Instant::now();
    let p = Params {
        quality: Quality::Fast,
        ..params(70.0)
    };
    r.pb.set_params(&p);
    let call_ms = t.elapsed().as_secs_f64() * 1e3;
    assert!(r.session().swap_pending);
    r.run_to(1300.0);
    assert!(!r.session().swap_pending);
    assert_eq!(
        r.session().retired,
        1,
        "the old stretcher was retired: the swap completed"
    );
    assert_near(r.pos_ms(), expected_ms(1300.0, 10.0, 0.0, 0.7), 20.0);
    (call_ms, build_ms)
}

/// The watchdog (and the host) may report one device loss more than once; that is
/// harmless, and playing again after the device comes back works.
#[test]
fn repeated_device_lost_is_harmless() {
    let Some(pcm) = song() else { return };
    let mut r = Rig::new(pcm, &params(100.0));
    r.run_to(10.0);
    r.pb.play().unwrap();
    r.run_to(200.0);
    r.session().stream.set_hung(true);
    r.run_to(800.0);
    let lost = |r: &Rig| {
        let n = r.events.iter();
        n.filter(|e| **e == PlaybackEvent::DeviceLost).count()
    };
    assert_eq!(lost(&r), 1);
    // The control thread pauses on the first loss and the user plays again, still lost.
    r.pb.pause();
    let held = r.pos_ms();
    r.pb.play().unwrap();
    r.run_to(1500.0);
    assert!(lost(&r) >= 2, "{:?}", r.events);
    r.pb.pause();
    r.pb.pause();
    assert_near(r.pos_ms(), held, 25.0);
    r.session().stream.set_hung(false);
    r.pb.play().unwrap();
    let from = r.pos_ms();
    r.run_to(2000.0);
    assert!(r.pos_ms() > from + 400.0, "{} vs {from}", r.pos_ms());
}

/// `SPEC-PLAY-010` AC4: the end of the song is reported once it is heard, and the
/// playhead stays at the end.
#[test]
fn end_of_song_is_reported_when_heard() {
    let Some(pcm) = song() else { return };
    let mut r = Rig::new(pcm, &params(100.0));
    r.pb.seek(Time::from_secs(9.9));
    r.run_to(10.0);
    r.pb.play().unwrap();
    r.run_to(100.0);
    assert!(!r.events.contains(&PlaybackEvent::EndOfSong));
    r.run_to(200.0);
    assert!(
        r.events.contains(&PlaybackEvent::EndOfSong),
        "{:?}",
        r.events
    );
    assert_near(r.pos_ms(), 10_000.0, 1.0);
    r.pb.pause();
    assert_near(r.pos_ms(), 10_000.0, 1.0);
}

/// Review: seeks at 30 Hz, faster than spares are built, then play. The old audio in the
/// ring is never resumed: until the newest chain is heard, the output is silent and the
/// position is the last target; then it runs from there.
#[test]
fn rapid_seeks_then_play_never_resume_old_audio() {
    let Some(pcm) = song() else { return };
    let mut r = Rig::new(pcm, &params(100.0));
    r.run_to(10.0);
    r.pb.play().unwrap();
    r.run_to(300.0);
    let old = r.session().generation;
    r.pb.pause();
    let step = Duration::from_millis(33);
    for i in 0..10 {
        r.pb.seek(Time::from_secs(1.0 + 0.5 * f64::from(i)));
        r.clock.advance_and_settle(step, step);
    }
    // Wall time for the DSP thread to render the chains already sent (a debug build of
    // R3 is slow); the spares for the later seeks take longer than this to build.
    std::thread::sleep(Duration::from_millis(60));
    r.pb.play().unwrap();
    let pending = r.session().seek_pending;
    let tick = Duration::from_millis(10);
    for _ in 0..10 {
        r.clock.advance_and_settle(tick, tick);
        let s = r.session().shared.stamp.load(16).unwrap();
        // Heard: silence (holding), or the newest chain; never the old audio running.
        let newest = s.generation == r.session().generation;
        assert!(s.step == 0.0 || newest, "{s:?}, old generation {old}");
        if r.session().seek_pending {
            // Waiting for the chain at the last target: that is what is reported, and
            // nothing (no chain sent for an earlier seek either) is heard.
            assert_eq!(r.pos_ms(), 5500.0);
            assert_eq!(s.step, 0.0, "{s:?}");
        }
    }
    eprintln!("seek still waiting for a spare at play: {pending}");
    r.settle();
    let now = r.clock.now_ns() as f64 / 1e6;
    r.run_to(now + 200.0);
    let p1 = r.pos_ms();
    assert!((5500.0..=5700.0).contains(&p1), "{p1}");
    r.run_to(now + 400.0);
    assert_near(r.pos_ms() - p1, 200.0, 1.0);
}

/// Wraps heard in `events`.
fn wraps(events: &[PlaybackEvent]) -> u32 {
    let n = events.iter().map(|e| match e {
        PlaybackEvent::LoopWrapped { count } => *count,
        _ => 0,
    });
    n.sum()
}

/// The loop [1.0 s, `b`) of the 10 s song.
fn lp(b: f64) -> Option<LoopRegion> {
    let t = Time::from_secs;
    Some(LoopRegion::new(t(1.0), t(b), t(10.0)).value)
}

/// `SPEC-LOOP-001` AC5, `SPEC-LOOP-002` AC5: play from 0.5 s into a loop [1.0, 1.5) s. The
/// playhead stays inside and follows the folded timeline within 2 ms (away from the
/// wrap, where it holds one callback); every wrap is reported once, as heard. (Starting
/// at 0.5 s, not 0, keeps two wraps at 70 % in a shorter run.)
#[test]
fn loop_positions_and_wraps() {
    let Some(pcm) = song() else { return };
    for speed in [1.0, 0.7] {
        let mut r = Rig::new(pcm.clone(), &params(speed * 100.0));
        r.pb.set_loop(&looped(lp(1.5), 10.0));
        r.pb.seek(Time::from_secs(0.5));
        r.run_to(10.0);
        r.pb.play().unwrap();
        let mut t = 10.0;
        while t < 2500.0 {
            t += 10.0;
            r.run_to(t);
            let e = expected_ms(t, 10.0, 500.0, speed);
            let (pos, phase) = (r.pos_ms(), (e - 1000.0).rem_euclid(500.0));
            if e >= 1000.0 {
                assert!((999.0..1501.0).contains(&pos), "{speed}: {pos} ms at {t}");
            }
            if (600.0..1000.0).contains(&e) || e >= 1000.0 && phase > 25.0 * speed {
                let want = if e < 1500.0 { e } else { 1000.0 + phase };
                assert_near(pos, want, 2.0);
            }
        }
        let want = ((expected_ms(t, 10.0, 500.0, speed) - 1000.0) / 500.0).floor() as u32;
        assert!(want >= 2, "{speed}: {want} wraps");
        assert_eq!(wraps(&r.events), want, "{speed}");
    }
}

/// `SPEC-PLAY-011` with a loop: a seek inside loops; past B plays on; before A plays
/// into the loop (`SPEC-LOOP-001` AC5).
#[test]
fn seeks_inside_and_outside_a_loop() {
    let Some(pcm) = song() else { return };
    let mut r = Rig::new(pcm, &params(100.0));
    r.pb.set_loop(&looped(lp(1.5), 10.0));
    r.pb.seek(Time::from_secs(1.2));
    r.run_to(10.0);
    r.pb.play().unwrap();
    r.run_to(500.0);
    assert_near(
        r.pos_ms(),
        expected_ms(500.0, 10.0, 1200.0, 1.0) - 500.0,
        1.0,
    );
    let heard = |at: f64, now: f64| now - (next_callback_ms(at) + 5.0 + LATENCY_MS + LOOKAHEAD_MS);
    for (at, from, now, fold) in [(500.0, 2000.0, 1100.0, 0.0), (1100.0, 500.0, 2400.0, 500.0)] {
        r.pb.seek(Time::from_secs(from / 1e3));
        r.settle();
        let before = wraps(&r.events);
        r.run_to(now);
        assert_near(r.pos_ms(), from + heard(at, now) - fold, 1.0);
        assert_eq!(wraps(&r.events) - before, u32::from(fold > 0.0));
    }
}

/// `SPEC-LOOP-003` AC4: a B moved ahead applies to this pass; a B moved behind the
/// playhead wraps at once.
#[test]
fn loop_changes_while_playing() {
    let Some(pcm) = song() else { return };
    let mut r = Rig::new(pcm, &params(100.0));
    r.pb.set_loop(&looped(lp(1.5), 10.0));
    r.pb.seek(Time::from_secs(1.0));
    r.run_to(10.0);
    r.pb.play().unwrap();
    // The reader runs ahead of the listener by the ring and the stretcher's look-ahead.
    r.run_to(200.0);
    r.pb.set_loop(&looped(lp(1.8), 10.0));
    r.run_to(800.0);
    assert_near(r.pos_ms(), expected_ms(800.0, 10.0, 1000.0, 1.0), 1.0);
    assert_eq!(wraps(&r.events), 0);
    r.pb.set_loop(&looped(lp(1.3), 10.0));
    r.run_to(1000.0);
    assert!((1000.0..1300.0).contains(&r.pos_ms()), "{}", r.pos_ms());
    assert_eq!(wraps(&r.events), 1);
}

/// Review fix: a wrap of the chain before a seek, heard but not yet polled when the seek
/// comes, is not reported (the control thread counts passes from the seek).
#[test]
fn wraps_from_before_a_seek_are_not_reported() {
    let Some(pcm) = song() else { return };
    let mut r = Rig::new(pcm, &params(100.0));
    r.pb.set_loop(&looped(lp(1.5), 10.0));
    r.pb.seek(Time::from_secs(1.0));
    r.run_to(10.0);
    r.pb.play().unwrap();
    r.run_to(530.0);
    // On past the wrap (heard at ≈ 545 ms, stamped at the 555 ms callback), unpolled.
    let step = Duration::from_millis(30);
    r.clock.advance_and_settle(step, step);
    let st = r.session().shared.stamp.load(16).unwrap();
    assert_eq!(st.wraps, 1, "the wrap was heard");
    let before = wraps(&r.events);
    r.pb.seek(Time::from_secs(1.2));
    r.settle();
    r.run_to(700.0);
    assert_eq!(wraps(&r.events), before);
}

/// The trainer 50 → 75 % in one step at the first wrap of [1.0, 1.5), playing from A at
/// `run_to(10)`; returns the rig and the time (ms) the first wrap is heard.
fn trainer_rig(settings: TrainerSettings) -> (Rig, f64) {
    let pcm = song().unwrap();
    let mut r = Rig::new(pcm, &params(settings.start.ratio() * 100.0));
    r.pb.set_loop(&looped(lp(1.5), 10.0));
    r.pb.set_trainer(Some(settings));
    r.pb.seek(Time::from_secs(1.0));
    r.run_to(10.0);
    r.pb.play().unwrap();
    let speed = settings.start.ratio();
    (
        r,
        next_callback_ms(10.0) + LATENCY_MS + LOOKAHEAD_MS + 500.0 / speed,
    )
}

/// The position's rate over `ms` from now.
fn rate(r: &mut Rig, ms: f64) -> f64 {
    let (t, p) = (r.clock.now_ns() as f64 / 1e6, r.pos_ms());
    r.run_to(t + ms);
    (r.pos_ms() - p) / ms
}

/// Review fix (`SPEC-TRAIN-001` AC7): a stop after the step is rendered, before it is
/// heard, keeps it (no jump back mid-pass) and reports the speed kept.
#[test]
fn stopping_the_trainer_keeps_a_rendered_step() {
    if song().is_none() {
        return;
    }
    let pct = |p| Speed::from_percent(p).value;
    let (mut r, wrap) = trainer_rig(TrainerSettings::new(pct(50.0), pct(75.0), 25.0, 1));
    r.run_to(wrap - 15.0);
    assert_eq!(wraps(&r.events), 0, "not heard yet");
    r.pb.set_trainer(None);
    r.run_to(wrap + 100.0);
    assert_near(rate(&mut r, 200.0), 0.75, 0.01);
    let kept = r.events.iter().filter_map(|e| match e {
        PlaybackEvent::TrainerStopped { speed } => Some(*speed),
        _ => None,
    });
    assert_eq!(kept.collect::<Vec<_>>(), [pct(75.0)]);
    // A manual speed after the stop applies, and nothing more is reported.
    r.pb.set_params(&params(60.0));
    r.run_to(wrap + 550.0);
    assert_near(rate(&mut r, 150.0), 0.6, 0.01);
}

/// Review round 2: an explicit speed equal to the old one, sent with the stop, wins over a
/// step already rendered (only a bare stop keeps it).
#[test]
fn an_explicit_speed_with_the_stop_drops_a_rendered_step() {
    if song().is_none() {
        return;
    }
    let pct = |p| Speed::from_percent(p).value;
    let (mut r, wrap) = trainer_rig(TrainerSettings::new(pct(50.0), pct(75.0), 25.0, 1));
    r.run_to(wrap - 15.0);
    r.pb.cancel_trainer();
    r.pb.set_params(&params(50.0));
    // Audio queued at 75% may still play: a speed change is heard within 250 ms
    // (SPEC-PLAY-020 AC3). A kept step would stay at 75% for the whole pass.
    r.run_to(wrap + 300.0);
    assert_near(rate(&mut r, 150.0), 0.5, 0.01);
    let kept = r
        .events
        .iter()
        .any(|e| matches!(e, PlaybackEvent::TrainerStopped { .. }));
    assert!(!kept, "nothing kept, nothing reported");
}

/// Review fix: a seek during a run starts the new chain at the speed reached, and its
/// first wrap steps on from the passes heard (`speed_after(base + 1)`).
#[test]
fn a_seek_during_a_run_goes_on_from_the_passes_heard() {
    if song().is_none() {
        return;
    }
    let pct = |p| Speed::from_percent(p).value;
    let (mut r, wrap) = trainer_rig(TrainerSettings::new(pct(50.0), pct(80.0), 10.0, 1));
    r.run_to(wrap + 500.0 / 0.6 + 50.0);
    assert_eq!((wraps(&r.events), r.pb.trainer.2), (2, 2));
    r.pb.seek(Time::from_secs(1.2));
    r.settle();
    let t = r.clock.now_ns() as f64 / 1e6;
    r.run_to(t + 100.0);
    assert_near(rate(&mut r, 200.0), 0.7, 0.01);
    r.run_to(t + 550.0);
    assert_eq!(wraps(&r.events), 3);
    assert_near(rate(&mut r, 200.0), 0.8, 0.01);
}

/// M2-07a2: `seek_loop_start` reaches the new chain: at A − pre-roll (0.7 s) the count-in
/// (2 beats at 120 BPM = 1 s) plays first, the playhead holding at the start, then the
/// pre-roll plays into the loop.
#[test]
fn a_loop_start_counts_in_then_plays_the_pre_roll() {
    let Some(pcm) = song() else { return };
    let mut r = Rig::new(pcm, &params(100.0));
    let grid = lento_types::TempoGrid::new(120.0, Time::ZERO, 4).value;
    r.pb.set_loop(&crate::LoopSettings {
        pre_roll: 0.3,
        count_in: 2,
        grid: Some(grid),
        ..looped(lp(1.5), 10.0)
    });
    r.pb.seek_loop_start(Time::from_secs(0.7));
    r.run_to(10.0);
    r.pb.play().unwrap();
    // The rest is the count-in (1 s) minus the 0.3 s pre-roll under its last beats.
    for t in [300.0, 700.0] {
        r.run_to(t);
        assert_near(r.pos_ms(), 700.0, 1.0);
    }
    r.run_to(1200.0);
    assert_near(
        r.pos_ms(),
        expected_ms(1200.0 - 700.0, 10.0, 700.0, 1.0),
        2.0,
    );
}

/// Review fix: a pause in the count-in (the playhead still at the loop start) resumes
/// with the whole count-in again (`SPEC-LOOP-012` AC3); a pause once the pre-roll plays
/// does not.
#[test]
fn a_pause_in_the_count_in_counts_in_again() {
    let Some(pcm) = song() else { return };
    let mut r = Rig::new(pcm, &params(100.0));
    let grid = lento_types::TempoGrid::new(120.0, Time::ZERO, 4).value;
    r.pb.set_loop(&crate::LoopSettings {
        pre_roll: 0.3,
        count_in: 2,
        grid: Some(grid),
        ..looped(lp(1.5), 10.0)
    });
    r.pb.seek_loop_start(Time::from_secs(0.7));
    r.run_to(10.0);
    r.pb.play().unwrap();
    r.run_to(300.0);
    r.pb.pause();
    r.run_to(400.0);
    r.pb.play().unwrap();
    // The 0.7 s rest starts again at the resume.
    for t in [900.0, 1100.0] {
        r.run_to(t);
        assert_near(r.pos_ms(), 700.0, 1.0);
    }
    r.run_to(1600.0);
    assert_near(
        r.pos_ms(),
        expected_ms(1600.0 - 700.0, 400.0, 700.0, 1.0),
        2.0,
    );
    // Paused in the pre-roll: resumes there, no count-in.
    r.pb.pause();
    let at = r.pos_ms();
    r.run_to(1700.0);
    r.pb.play().unwrap();
    r.run_to(1900.0);
    assert_near(r.pos_ms(), expected_ms(1900.0, 1700.0, at, 1.0), 2.0);
}

/// Spares are built one per key per round, the one-channel key first, so a seek after
/// `attach` in mono waits for two builds, not three (`SPEC-PLAY-011` AC2).
#[test]
fn refills_interleave_with_the_one_channel_key_first() {
    let full = key(Quality::Best);
    let mono = Key {
        channels: 1,
        ..full
    };
    assert_eq!(
        super::refills(&[mono, full], |_| 0),
        [mono, full, mono, full]
    );
    assert_eq!(
        super::refills(&[mono, full], |k| usize::from(k == full)),
        [mono, full, mono]
    );
    assert_eq!(super::refills(&[full], |_| 2), []);
}
