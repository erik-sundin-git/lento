// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)]
//! SPEC-EXP-040 AC3: playback goes on without dropouts while an export runs in the
//! background (null backend; an xrun is a dry render-ahead ring or a device xrun).
//!
//! The clock moves 1 ms of audio per 10 ms of wall time. At 1:1 this failed on an idle
//! 4-core VM with no export at all: the host stalls a vCPU for up to ~0.2-0.45 s
//! (a 2 ms sleep overshoots by 200 ms), longer than the ~50 ms render-ahead ring, and a
//! debug-build DSP thread needs about half a core (more when busy loops share its core).
//! With 10x slack such stalls fit in the ring; an export that blocks the DSP thread, or
//! leaves it no CPU (the export runs at a lower priority, checked below and in
//! `lento-render`), still dries it.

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

/// Whether a thread named `export` runs at a higher nice value than `engine-dsp` (Linux).
fn export_runs_lower() -> bool {
    let Ok(tasks) = std::fs::read_dir("/proc/self/task") else {
        return false;
    };
    let (mut export, mut dsp) = (None, None);
    for t in tasks.flatten() {
        let comm = std::fs::read_to_string(t.path().join("comm")).unwrap_or_default();
        let stat = std::fs::read_to_string(t.path().join("stat")).unwrap_or_default();
        // Field 19 (nice), counted after the `(comm)` field.
        let nice = stat
            .rsplit(") ")
            .next()
            .and_then(|r| r.split(' ').nth(16))
            .and_then(|n| n.parse::<i32>().ok());
        match comm.trim() {
            "export" => export = nice,
            "engine-dsp" => dsp = nice,
            _ => {}
        }
    }
    matches!((export, dsp), (Some(e), Some(d)) if e > d)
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
    let (step, audio) = (Duration::from_millis(10), Duration::from_millis(1));
    let (mut xruns, mut seen, mut lower) = (0, false, !cfg!(target_os = "linux"));
    let mut export = ExportRun::start(ExportRequest {
        song: long,
        out: d.path().join("o.flac"),
        settings: Settings::default(),
        format: Format::Flac16,
        overwrite: false,
        stems: None,
    });
    let start = engine.snapshot().position.secs();
    let (end, mut after, mut ticks) = (Instant::now() + Duration::from_secs(60), 0, 0);
    // 100 ticks after the first progress, and at least 0.6 s of audio.
    while after < 100 || ticks < 600 {
        ticks += 1;
        assert!(Instant::now() < end, "the export never reported progress");
        std::thread::sleep(step);
        clock.advance_and_settle(audio, audio);
        lower = lower || export_runs_lower();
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
    assert!(engine.snapshot().position.secs() > start + 0.4, "playing");
    assert!(
        lower,
        "the export thread runs below the engine's DSP thread"
    );
    assert_eq!(xruns, 0, "xruns during the export");
}
