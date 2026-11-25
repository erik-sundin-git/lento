// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)]
//! SPEC-EXP-040 AC3: playback goes on without dropouts while an export runs in the
//! background (null backend; an xrun is a dry render-ahead ring or a device xrun).

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use lento_audio_out::{ManualClock, NullOutput};
use lento_engine::{AudioPlayback, Command, Engine, EngineConfig, Event, PlayState};
use lento_render::background::{
    Request as ExportRequest, Running as ExportRun, Update as ExportUpdate,
};
use lento_render::{Format, Settings};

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
fn playback_has_no_xruns_during_an_export() {
    let d = tempfile::tempdir().unwrap();
    let (play, long) = (d.path().join("play.wav"), d.path().join("long.wav"));
    wav(&play, 30);
    wav(&long, 400);
    let clock = Arc::new(ManualClock::default());
    let pb = AudioPlayback::new(NullOutput::new(clock.clone())).unwrap();
    let (engine, events) = Engine::with_playback(EngineConfig::default(), pb).unwrap();
    engine.send(Command::Load { path: play });
    std::thread::sleep(Duration::from_millis(1500));
    engine.send(Command::Play);
    let deadline = Instant::now() + Duration::from_secs(20);
    while engine.snapshot().state != PlayState::Playing {
        assert!(Instant::now() < deadline, "never played");
        std::thread::sleep(Duration::from_millis(10));
    }
    let step = Duration::from_millis(10);
    let (mut xruns, mut seen) = (0, false);
    let mut export = ExportRun::start(ExportRequest {
        song: long,
        out: d.path().join("o.flac"),
        settings: Settings::default(),
        format: Format::Flac16,
        overwrite: false,
    });
    let start = engine.snapshot().position.secs();
    let (end, mut after) = (Instant::now() + Duration::from_secs(60), 0);
    while after < 100 {
        assert!(Instant::now() < end, "the export never reported progress");
        // Paced like real time: the render-ahead thread gets 10 ms of wall time per 10 ms.
        std::thread::sleep(step);
        clock.advance_and_settle(step, step);
        seen |= export
            .poll()
            .iter()
            .any(|u| matches!(u, ExportUpdate::Progress(_)));
        xruns += events
            .try_iter()
            .filter(|e| matches!(e, Event::Xrun { .. }))
            .count();
        after += usize::from(seen);
    }
    assert!(seen, "the export was working while the song played");
    assert!(engine.snapshot().position.secs() > start + 1.0, "playing");
    assert_eq!(xruns, 0, "xruns during the export");
}
