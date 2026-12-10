// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)]
//! SPEC-DSP-041 AC2: playback goes on without dropouts while a stem split runs (null
//! backend; an xrun is a dry render-ahead ring or a device xrun). Measured like
//! `export_playback.rs`: the clock moves 1 ms of audio per 10 ms of wall time, so host
//! stalls fit in the render-ahead ring.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lento_audio_out::{ManualClock, NullOutput};
use lento_control::stems::{Backend, Cache, Opened, open_in};
use lento_engine::{AudioPlayback, Command, Engine, EngineConfig, Event, PlayState};

fn wav(p: &Path, secs: u32) {
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 44100,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(p, spec).unwrap();
    for i in 0..44100 * secs {
        let s = ((i % 100) as i16 - 50) * 100;
        w.write_sample(s).unwrap();
        w.write_sample(s).unwrap();
    }
    w.finalize().unwrap();
}

#[test]
fn playback_has_no_xruns_during_a_stem_split() {
    let d = tempfile::tempdir().unwrap();
    let play = d.path().join("play.wav");
    wav(&play, 30);
    let clock = Arc::new(ManualClock::default());
    let pb = AudioPlayback::new(NullOutput::new(clock.clone())).unwrap();
    let (engine, events) = Engine::with_playback(EngineConfig::default(), pb).unwrap();
    engine.send(Command::Load { path: play });
    std::thread::sleep(Duration::from_millis(1500));
    let pcm = engine.song_pcm().unwrap();
    engine.send(Command::Play);
    let deadline = Instant::now() + Duration::from_secs(20);
    while engine.snapshot().state != PlayState::Playing {
        assert!(Instant::now() < deadline, "never played");
        std::thread::sleep(Duration::from_millis(10));
    }
    // 30 s of audio is ~323 chunks of 4096 frames: at 20 ms each the split runs ~6 s.
    let cache = Cache::at(d.path().join("cache"));
    let Opened::Splitting(split) =
        open_in(&cache, "song", &Backend::FakeSlow(3, 20), pcm, None).unwrap()
    else {
        panic!("expected a running split");
    };
    let (step, audio) = (Duration::from_millis(10), Duration::from_millis(1));
    let start = engine.snapshot().position.secs();
    let (mut xruns, mut ticks, mut during) = (0, 0, 0);
    let end = Instant::now() + Duration::from_secs(60);
    // At least 100 ticks (1 s of wall time) with the split running, and 0.6 s of audio.
    while during < 100 || ticks < 600 {
        ticks += 1;
        assert!(
            Instant::now() < end,
            "the split ended too early or never ran"
        );
        assert!(
            ticks < 100 || during > 0 || !split.is_finished(),
            "the split finished before 1 s: it did not overlap playback"
        );
        std::thread::sleep(step);
        clock.advance_and_settle(audio, audio);
        xruns += events
            .try_iter()
            .filter(|e| matches!(e, Event::Xrun { .. }))
            .count();
        during += usize::from(!split.is_finished());
    }
    assert!(engine.snapshot().position.secs() > start + 0.4, "playing");
    split.cancel();
    let _ = split.finish();
    assert_eq!(xruns, 0, "xruns during the split");
}
