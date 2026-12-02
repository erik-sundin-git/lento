// SPDX-License-Identifier: GPL-3.0-or-later
//! Loading (progress, cancel, errors and recovery), parameter clamping, and events from
//! the audio side, with no audio (`SPEC-PLAY-001`, `SPEC-PLAY-020`).
#![allow(clippy::unwrap_used)]

use crate::common;

use std::time::Duration;

use common::{Harness, song};
use lento_engine::{Command, EngineError, Event, PlayState, PlaybackEvent};
use lento_types::{Pitch, Speed, Time};

/// Progress events climb to 1.0, then `Decoded` gives the exact length.
#[test]
fn load_reports_progress() {
    let Some(path) = song() else { return };
    let h = Harness::new();
    h.engine.send(Command::Load { path });
    let (mut fractions, mut frames) = (Vec::new(), 0);
    let duration = loop {
        match h.events.recv_timeout(Duration::from_secs(10)).unwrap() {
            Event::LoadProgress {
                frames: f,
                fraction,
            } => {
                assert!(f >= frames, "frames never go back");
                frames = f;
                fractions.push(fraction.unwrap());
            }
            Event::Decoded { duration } => break duration,
            _ => {}
        }
    };
    // A fast decode may finish in one chunk, so only one event is guaranteed.
    assert!(!fractions.is_empty());
    assert!(fractions.is_sorted(), "{fractions:?}");
    assert_eq!(fractions.last(), Some(&1.0));
    assert_eq!(frames, lento_testkit::fixtures::FRAMES as u64);
    assert_eq!(duration, Time::from_secs(10.0));
    assert_eq!(h.engine.snapshot().duration, Some(duration));
    assert_eq!(h.engine.snapshot().song, 1);
}

/// A second load supersedes one still opening: the first never reports (`SPEC-PLAY-001`
/// AC7). The first load is a FIFO, so it is still in flight for certain.
#[cfg(unix)]
#[test]
fn second_load_cancels_the_first() {
    let Some(path) = song() else { return };
    let mut h = Harness::new();
    let fifo = h.fifo();
    assert_eq!(
        h.run(Command::Load { path: fifo }, 2),
        ["LoadStarted", "Loading"]
    );
    let got = h.run_until(Command::Load { path: path.clone() }, "Ready");
    assert_eq!(got, ["LoadStarted", "Loaded", "Position 0:00.000", "Ready"]);
    h.wait_decoded();
    // The superseded open now fails; nothing is reported and nothing changes.
    h.release_fifos();
    let late: Vec<_> =
        std::iter::from_fn(|| h.events.recv_timeout(Duration::from_millis(200)).ok())
            .filter_map(|e| common::name(&e))
            .collect();
    assert!(late.is_empty(), "{late:?}");
    assert_eq!(h.state(), PlayState::Ready);
}

/// A failed first load goes to `Error`, naming the file; a new `Load` recovers.
#[test]
fn load_error_then_recovery() {
    let Some(path) = song() else { return };
    let h = Harness::new();
    let missing = std::path::PathBuf::from("/nonexistent/missing.flac");
    h.engine.send(Command::Load {
        path: missing.clone(),
    });
    let mut error = None;
    let mut names = Vec::new();
    while names.last().is_none_or(|n| n != "Error") {
        let e = h.events.recv_timeout(Duration::from_secs(10)).unwrap();
        if let Event::Error(EngineError::Decode(d)) = &e {
            error = Some(d.path.clone());
        }
        names.extend(common::name(&e));
    }
    assert_eq!(names, ["LoadStarted", "Loading", "Failed", "Error"]);
    assert_eq!(error, Some(missing));
    let got = h.run_until(Command::Load { path }, "Ready");
    assert_eq!(
        got,
        [
            "LoadStarted",
            "Loading",
            "Loaded",
            "Position 0:00.000",
            "Ready"
        ]
    );
}

/// A failed load leaves a playing song playing (`SPEC-PLAY-001` AC4).
#[test]
fn load_error_keeps_the_current_song() {
    if song().is_none() {
        return;
    }
    let h = Harness::new();
    h.load_song();
    h.run(Command::Play, 1);
    let path = "/nonexistent/x.mp3".into();
    assert_eq!(
        h.run(Command::Load { path }, 2),
        ["LoadStarted", "LoadFailed"]
    );
    let snap = h.engine.snapshot();
    assert_eq!(
        (snap.state, snap.loading, snap.song),
        (PlayState::Playing, false, 1)
    );
}

/// Review fix 1: the audio side refusing the new song leaves the old one playing.
#[test]
fn attach_failure_keeps_the_current_song() {
    let Some(path) = song() else { return };
    let h = Harness::new();
    h.load_song();
    h.run(
        Command::Seek {
            pos: Time::from_secs(4.0),
        },
        1,
    );
    h.run(Command::Play, 1);
    h.fail_attach
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let got = h.run_until(Command::Load { path }, "LoadFailed");
    assert_eq!(got, ["LoadStarted", "LoadFailed"]);
    let snap = h.engine.snapshot();
    assert_eq!(
        (snap.state, snap.loading, snap.song),
        (PlayState::Playing, false, 1)
    );
    assert_eq!(snap.position, Time::from_secs(4.0));
    assert_eq!(snap.duration, Some(Time::from_secs(10.0)));
}

/// Review fix 1: a file cut off partway, loaded while a song plays, replaces it and plays
/// what it has (the decoder ends it cleanly at the cut).
#[test]
fn truncated_file_plays_what_it_has() {
    let Some(path) = song() else { return };
    let bytes = std::fs::read(&path).unwrap();
    let cut = std::env::temp_dir().join(format!("lento-engine-cut-{}.wav", std::process::id()));
    std::fs::write(&cut, &bytes[..bytes.len() * 6 / 10]).unwrap();
    let h = Harness::new();
    h.load_song();
    h.run(Command::Play, 1);
    let got = h.run_until(Command::Load { path: cut.clone() }, "Ready");
    assert_eq!(got, ["LoadStarted", "Loaded", "Position 0:00.000", "Ready"]);
    h.wait_decoded();
    let snap = h.engine.snapshot();
    let secs = snap.duration.unwrap().secs();
    assert!((5.5..6.5).contains(&secs), "{secs}");
    assert_eq!(snap.song, 2);
    let _ = std::fs::remove_file(cut);
}

/// Review fix 1: the old song keeps playing while the new file is open but has no
/// decoded chunk yet. A FIFO feeds the new file in two parts.
#[cfg(unix)]
#[test]
fn old_song_plays_until_the_new_one_has_audio() {
    use std::io::Write;
    let Some(path) = song() else { return };
    let bytes = std::fs::read(&path).unwrap();
    let mut h = Harness::new();
    h.load_song();
    h.run(Command::Play, 1);
    let fifo = h.fifo();
    let (go_tx, go_rx) = crossbeam_channel::bounded::<()>(0);
    let writer = {
        let fifo = fifo.clone();
        std::thread::spawn(move || {
            let mut w = std::fs::OpenOptions::new().write(true).open(&fifo).unwrap();
            // Header plus well under one chunk (65,536 frames = 256 KiB).
            w.write_all(&bytes[..64 * 1024]).unwrap();
            go_rx.recv().unwrap();
            let _ = w.write_all(&bytes[64 * 1024..]);
        })
    };
    h.engine.send(Command::Load { path: fifo });
    assert_eq!(h.next(), "LoadStarted");
    std::thread::sleep(Duration::from_millis(200));
    let snap = h.engine.snapshot();
    assert_eq!(
        (snap.state, snap.loading, snap.song),
        (PlayState::Playing, true, 1)
    );
    go_tx.send(()).unwrap();
    let got: Vec<_> = (0..3).map(|_| h.next()).collect();
    assert_eq!(got, ["Loaded", "Position 0:00.000", "Ready"]);
    writer.join().unwrap();
    assert_eq!(h.engine.snapshot().song, 2);
}

/// Out-of-range settings are clamped, warned about, and echoed (`SPEC-PLAY-020` AC1).
#[test]
fn params_are_clamped_and_echoed() {
    let h = Harness::new();
    let echo = |cmd: Command, warned: bool| {
        h.engine.send(cmd);
        let mut warnings = 0;
        loop {
            match h.events.recv_timeout(Duration::from_secs(10)).unwrap() {
                Event::Warning(_) => warnings += 1,
                Event::ParamsChanged(p) => {
                    assert_eq!(warnings, usize::from(warned));
                    assert_eq!(p, h.engine.snapshot().params);
                    return p;
                }
                e => panic!("unexpected {e:?}"),
            }
        }
    };
    assert_eq!(echo(Command::SetSpeed(3.0), true).speed, Speed::MAX);
    assert_eq!(echo(Command::SetSpeed(0.1), true).speed, Speed::MIN);
    assert_eq!(echo(Command::SetSpeed(f64::NAN), true).speed, Speed::NORMAL);
    assert_eq!(echo(Command::SetSpeed(0.7), false).speed.percent(), 70.0);
    let p = echo(
        Command::SetPitch {
            semitones: 20,
            cents: 0,
        },
        true,
    )
    .pitch;
    assert_eq!(p, Pitch::from_cents(Pitch::MAX_CENTS).value);
    let p = echo(
        Command::SetPitch {
            semitones: -1,
            cents: -85,
        },
        false,
    )
    .pitch;
    assert_eq!((p.semitones(), p.cents()), (-2, 15));
    // Up to +12 dB since M4-08 (`SPEC-PLAY-050` AC1, the limiter holds the peaks).
    assert_eq!(echo(Command::SetVolume(6.0), false).volume_db, 6.0);
    assert_eq!(echo(Command::SetVolume(20.0), true).volume_db, 12.0);
    assert_eq!(echo(Command::SetVolume(f32::NAN), true).volume_db, 0.0);
    let mute = echo(Command::SetVolume(f32::NEG_INFINITY), false).volume_db;
    assert_eq!(mute, f32::NEG_INFINITY);
}

/// The watchdog and the host may both report one device loss: the engine pauses and
/// reports it once. A later loss, after playing again, is reported again.
#[test]
fn repeated_device_lost_is_harmless() {
    if song().is_none() {
        return;
    }
    let h = Harness::new();
    h.load_song();
    h.run(Command::Play, 1);
    let inject = |events: &[PlaybackEvent]| h.script.lock().unwrap().extend(events);
    inject(&[PlaybackEvent::DeviceLost, PlaybackEvent::DeviceLost]);
    assert_eq!([h.next(), h.next()], ["Paused", "DeviceLost"]);
    // A late repeat while paused is drained (within a 10 ms tick) and changes nothing.
    inject(&[PlaybackEvent::DeviceLost]);
    while !h.script.lock().unwrap().is_empty() {
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(h.run(Command::Play, 1), ["Playing"]);
    inject(&[PlaybackEvent::DeviceLost, PlaybackEvent::DeviceLost]);
    assert_eq!([h.next(), h.next()], ["Paused", "DeviceLost"]);
    assert_eq!(h.state(), PlayState::Paused);
}

/// Xruns and device changes pass through; the end of the song pauses there
/// (`SPEC-PLAY-010` AC4).
#[test]
fn playback_events_pass_through() {
    if song().is_none() {
        return;
    }
    let h = Harness::new();
    h.load_song();
    h.run(Command::Play, 1);
    h.script.lock().unwrap().extend([
        PlaybackEvent::Xrun { count: 2 },
        PlaybackEvent::DeviceChanged,
        PlaybackEvent::EndOfSong,
    ]);
    let got = [h.next(), h.next(), h.next()];
    assert_eq!(got, ["Xrun { count: 2 }", "DeviceChanged", "Paused"]);
}

/// M1-09a review: with an output stream open and no song, audio-side events still arrive
/// within a few ticks instead of waiting for the next command.
#[test]
fn device_events_arrive_with_no_song_while_a_stream_is_open() {
    let h = Harness::new();
    h.wants_poll
        .store(true, std::sync::atomic::Ordering::Relaxed);
    // Wake the control thread once so it re-reads `wants_poll`.
    assert_eq!(h.run(Command::SetBypass(false), 1), ["Params"]);
    h.script
        .lock()
        .unwrap()
        .extend([PlaybackEvent::DeviceChanged]);
    let e = h.events.recv_timeout(Duration::from_millis(500)).unwrap();
    assert!(matches!(e, Event::DeviceChanged), "{e:?}");
}

/// M1-09a review: a decoder stuck on slow I/O does not block the control thread. The
/// FIFO delivers a WAV header and then nothing; `Unload` still answers at once.
#[cfg(unix)]
#[test]
fn a_stuck_decoder_does_not_block_commands() {
    use std::io::Write;
    let Some(path) = song() else { return };
    let bytes = std::fs::read(&path).unwrap();
    let mut h = Harness::new();
    let fifo = h.fifo();
    let (go_tx, go_rx) = crossbeam_channel::bounded::<()>(0);
    let writer = {
        let fifo = fifo.clone();
        std::thread::spawn(move || {
            let mut w = std::fs::OpenOptions::new().write(true).open(&fifo).unwrap();
            w.write_all(&bytes[..64 * 1024]).unwrap();
            let _ = go_rx.recv();
        })
    };
    assert_eq!(
        h.run(Command::Load { path: fifo }, 2),
        ["LoadStarted", "Loading"]
    );
    // Let the open finish and the decode block on the FIFO.
    std::thread::sleep(Duration::from_millis(200));
    let t = std::time::Instant::now();
    h.engine.send(Command::Unload);
    assert_eq!(h.next(), "Empty");
    assert_eq!(h.run(Command::SetBypass(true), 1), ["Params"]);
    assert!(
        t.elapsed() < Duration::from_millis(500),
        "{:?}",
        t.elapsed()
    );
    drop(go_tx);
    writer.join().unwrap();
}

/// Review: an `attach` that fails (for example a device at another rate) while the new
/// song's decoder is stuck on I/O drops that song off the control thread too.
#[cfg(unix)]
#[test]
fn a_failed_attach_with_a_stuck_decoder_does_not_block_commands() {
    use std::io::Write;
    let Some(path) = song() else { return };
    let bytes = std::fs::read(&path).unwrap();
    let mut h = Harness::new();
    h.fail_attach
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let fifo = h.fifo();
    let (go_tx, go_rx) = crossbeam_channel::bounded::<()>(0);
    let writer = {
        let fifo = fifo.clone();
        std::thread::spawn(move || {
            let mut w = std::fs::OpenOptions::new().write(true).open(&fifo).unwrap();
            // More than one chunk (65,536 frames = 256 KiB): `attach` is tried, then the
            // decoder blocks on the FIFO.
            let _ = w.write_all(&bytes[..270 * 1024]);
            let _ = go_rx.recv();
        })
    };
    h.engine.send(Command::Load { path: fifo });
    assert_eq!([h.next(), h.next()], ["LoadStarted", "Loading"]);
    assert_eq!([h.next(), h.next()], ["Failed", "Error"]);
    let t = std::time::Instant::now();
    assert_eq!(h.run(Command::SetBypass(true), 1), ["Params"]);
    assert!(
        t.elapsed() < Duration::from_millis(500),
        "{:?}",
        t.elapsed()
    );
    drop(go_tx);
    writer.join().unwrap();
}

/// `song_pcm` is the current song's audio from `Loaded` on, `None` after `Unload` (M3-05).
#[test]
fn song_pcm_follows_load_and_unload() {
    let Some(path) = song() else { return };
    let h = Harness::new();
    assert!(h.engine.song_pcm().is_none());
    h.engine.send(Command::Load { path });
    loop {
        if let Event::Loaded { info } = h.events.recv_timeout(Duration::from_secs(10)).unwrap() {
            let pcm = h.engine.song_pcm().expect("set before Loaded");
            assert_eq!(pcm.sample_rate(), info.sample_rate);
            assert!(pcm.frames_ready() > 0);
            break;
        }
    }
    h.wait_decoded();
    let pcm = h.engine.song_pcm().unwrap();
    assert_eq!(pcm.length(), Some(lento_testkit::fixtures::FRAMES as u64));
    h.run_until(Command::Unload, "Empty");
    assert!(h.engine.song_pcm().is_none());
}
