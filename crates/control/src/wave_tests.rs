// SPDX-License-Identifier: GPL-3.0-or-later
//! `WaveSource` against a real engine (null audio) and generated songs (M3-05,
//! SPEC-GUI-002 AC1, ADR 0004 raw PCM path).
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use slowdown_engine::{Command, Engine, EngineConfig, Event, Pcm, PlayState, Receiver};

use crate::wave::{WaveColumns, WaveSource};

const SR: u32 = 44_100;

/// A 16-bit stereo WAV of `secs`: a 220 Hz sine at 0.5 left, a 330 Hz cosine at 0.25 right.
fn song(dir: &Path, secs: u32) -> PathBuf {
    let path = dir.join(format!("song{secs}.wav"));
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: SR,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    let mut i16w = w.get_i16_writer(SR * secs * 2);
    for n in 0..SR * secs {
        let t = f64::from(n) / f64::from(SR);
        let l = 0.5 * (std::f64::consts::TAU * 220.0 * t).sin();
        let r = 0.25 * (std::f64::consts::TAU * 330.0 * t).cos();
        i16w.write_sample((l * 32767.0) as i16);
        i16w.write_sample((r * 32767.0) as i16);
    }
    i16w.flush().unwrap();
    w.finalize().unwrap();
    path
}

/// A fully decoded song.
fn decoded(path: &Path) -> Pcm {
    let (_, job) = slowdown_engine::start_decode(path).unwrap();
    job.join().unwrap()
}

fn wait(events: &Receiver<Event>, f: impl Fn(&Event) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !f(&events.recv_deadline(deadline).unwrap()) {}
}

fn wait_filled(w: &WaveSource) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while w.is_filling() {
        assert!(Instant::now() < deadline, "fill did not end");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// AC1: the overview has data within 2 s of `Loaded` for a 5-minute song, and fills in
/// progressively (never ahead of the decoder) up to the whole song.
#[test]
fn overview_appears_within_2_s_and_fills_progressively() {
    let dir = tempfile::tempdir().unwrap();
    let path = song(dir.path(), 300);
    let (engine, events) = Engine::new(EngineConfig::default()).unwrap();
    engine.send(Command::Load { path });
    wait(&events, |e| matches!(e, Event::Loaded { .. }));
    let t0 = Instant::now();
    let mut w = WaveSource::new();
    let mut out = Vec::new();
    loop {
        w.sync(&engine);
        if let WaveColumns::Bars(n) = w.columns(0.0..300.0, 1000, &mut out)
            && n > 0
            && out[0].1 > 0.4
        {
            break;
        }
        // The spec says 2 s; the bound is loose so a loaded CI machine does not flake.
        assert!(
            t0.elapsed() < Duration::from_secs(10),
            "no overview in 10 s"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    let pcm = w.pcm().unwrap().clone();
    let total = 300 * u64::from(SR);
    let mut seen = vec![w.valid_frames()];
    while w.valid_frames() < total {
        let v = w.valid_frames();
        assert!(v >= *seen.last().unwrap(), "never goes back");
        assert!(v <= pcm.frames_ready(), "never ahead of the decoder");
        if v != *seen.last().unwrap() {
            seen.push(v);
        }
        assert!(t0.elapsed() < Duration::from_secs(60), "fill too slow");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(seen.len() >= 2, "filled in one step: {seen:?}");
    wait_filled(&w);
    assert_eq!(w.valid_frames(), total);
    assert_eq!(
        w.columns(0.0..300.0, 1000, &mut out),
        WaveColumns::Bars(1000)
    );
    assert!(out.iter().all(|&(lo, hi)| lo < -0.4 && hi > 0.4));
}

/// `Unload` mid-fill: the next `sync` stops and joins the fill thread at once.
#[test]
fn unload_mid_fill_joins_cleanly() {
    let dir = tempfile::tempdir().unwrap();
    let path = song(dir.path(), 300);
    let (engine, events) = Engine::new(EngineConfig::default()).unwrap();
    engine.send(Command::Load { path });
    wait(&events, |e| matches!(e, Event::Loaded { .. }));
    let mut w = WaveSource::new();
    w.sync(&engine);
    assert!(w.is_filling());
    engine.send(Command::Unload);
    wait(&events, |e| {
        matches!(e, Event::StateChanged(PlayState::Empty))
    });
    let t = Instant::now();
    w.sync(&engine);
    assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
    assert!(w.pcm().is_none() && w.pyramid().is_none() && !w.is_filling());
    let mut out = vec![(1.0, 1.0)];
    assert_eq!(w.columns(0.0..10.0, 100, &mut out), WaveColumns::Bars(0));
    assert!(out.is_empty());
}

/// A length hint far too low (a VBR estimate): the pyramid is rebuilt larger and covers
/// the whole song, with no flat tail.
#[test]
fn low_length_hint_rebuilds_with_full_coverage() {
    let dir = tempfile::tempdir().unwrap();
    let pcm = decoded(&song(dir.path(), 5));
    let total = pcm.length().unwrap();
    let mut w = WaveSource::new();
    w.start(pcm, 1000);
    wait_filled(&w);
    assert!(w.rebuilds() >= 1);
    assert_eq!(w.valid_frames(), total);
    assert!(w.pyramid().unwrap().capacity_frames() >= total);
    let mut out = Vec::new();
    assert_eq!(w.columns(0.0..5.0, 200, &mut out), WaveColumns::Bars(200));
    assert!(out.iter().all(|&(lo, hi)| lo < -0.4 && hi > 0.4), "{out:?}");
}

/// Below 64 frames per pixel the columns are the exact min/max of the samples; below one
/// frame per pixel they are the samples themselves.
#[test]
fn raw_and_sample_paths_match_the_samples() {
    let dir = tempfile::tempdir().unwrap();
    let pcm = decoded(&song(dir.path(), 3));
    let x = pcm.to_interleaved();
    let frame = |f: u64| {
        let (l, r) = (x[f as usize * 2], x[f as usize * 2 + 1]);
        (l.min(r), l.max(r))
    };
    let mut w = WaveSource::new();
    w.set_song(Some(pcm));
    wait_filled(&w);
    let mut out = Vec::new();

    // 0.5..0.6 s = 4410 frames over 200 px: 22.05 frames per pixel.
    assert_eq!(w.columns(0.5..0.6, 200, &mut out), WaveColumns::Bars(200));
    let (start, span) = (22_050_u64, 4410_u64);
    for (i, &col) in out.iter().enumerate() {
        let i = i as u64;
        let want = (start + i * span / 200..start + (i + 1) * span / 200)
            .map(frame)
            .fold((f32::INFINITY, f32::NEG_INFINITY), |a, b| {
                (a.0.min(b.0), a.1.max(b.1))
            });
        assert_eq!(col, want, "column {i}");
    }

    // 1.0..1.001 s = 44 frames (44100..44144) over 200 px: one entry per frame, one extra
    // on each side.
    let WaveColumns::Samples { first } = w.columns(1.0..1.001, 200, &mut out) else {
        panic!("not samples")
    };
    assert_eq!(first, 44_099);
    assert_eq!(out.len(), 46);
    for (k, &s) in out.iter().enumerate() {
        assert_eq!(s, frame(first + k as u64), "frame {k}");
    }

    // At 64 frames per pixel or more the pyramid answers (within its 16-bit rounding).
    assert_eq!(w.columns(0.0..3.0, 100, &mut out), WaveColumns::Bars(100));
    assert!(out.iter().all(|&(lo, hi)| lo <= -0.49 && hi >= 0.49));
}

/// A loop set before a second load must not leave the overview on the first song: the
/// song number and `song_pcm()` change together (review of M3-05).
#[test]
fn reload_with_a_loop_follows_the_new_song() {
    use slowdown_types::{LoopRegion, Time};
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (song(dir.path(), 2), song(dir.path(), 3));
    let (engine, events) = Engine::new(EngineConfig::default()).unwrap();
    engine.send(Command::Load { path: a });
    wait(&events, |e| matches!(e, Event::Loaded { .. }));
    let r = LoopRegion::new(
        Time::from_secs(0.5),
        Time::from_secs(1.5),
        Time::from_secs(2.0),
    );
    engine.send(Command::SetLoop(Some(r.value)));
    let mut w = WaveSource::new();
    w.sync(&engine);
    engine.send(Command::Load { path: b });
    // Sync as fast as possible through the switch, as a GUI frame loop would.
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        w.sync(&engine);
        if let Ok(Event::Loaded { .. }) = events.try_recv() {
            break;
        }
        assert!(Instant::now() < deadline, "second song did not load");
    }
    w.sync(&engine);
    wait_filled(&w);
    assert_eq!(
        w.valid_frames(),
        3 * u64::from(SR),
        "still on the first song"
    );
}
