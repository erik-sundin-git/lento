// SPDX-License-Identifier: GPL-3.0-or-later
//! `SPEC-EXP-001` AC1: a render (default real-time stretch mode) and a capture of live
//! playback (`AudioPlayback` on the null backend) with identical settings match after
//! latency alignment.
//!
//! The capture wraps `NullOutput` and copies what the audio callback produced (everything
//! the DAC would have heard, including the leading silence of the output latency).
//! Signals are generated; no audio is committed.
//!
//! Every case must meet the spec's -60 dBFS; `CASES` lists the measured residuals.
//!
//! The stream clock moves only once the DSP thread has filled the ring
//! ([`settle`]), so the capture does not depend on thread timing (M1-14): a fixed wall-time
//! pace let the ring run dry under load, at the latest at Rubber Band's end-of-stream
//! flush (one `process` of ≈ 12 ms in a debug build), and shifted the rest by a block.
#![allow(clippy::unwrap_used)]

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lento_audio_out::{
    AudioOutput, Clock, ManualClock, NullOutput, NullStream, OutputError, OutputRequest, RenderFn,
};
use lento_decode::{Pcm, open};
use lento_render::{Effects, Settings, render};
use lento_testkit::{measure::null_test, signal};
use lento_types::{Pitch, Quality, Speed, Time};

use super::tests::{settle, underruns};
use crate::{AudioPlayback, ChannelMode, EQ_BANDS, EqSettings, Params, Playback, PlaybackEvent};

pub(super) const SR: u32 = 48_000;
const SECS: f64 = 2.0;

/// One live capture at a time, so the tests' wall time stays short.
pub(super) static SERIAL: Mutex<()> = Mutex::new(());

/// `NullOutput` that also records every callback buffer.
pub(super) struct Capture {
    inner: NullOutput<ManualClock>,
    buf: Arc<Mutex<Vec<f32>>>,
}

impl AudioOutput for Capture {
    type Stream = NullStream<ManualClock>;

    fn open(&self, req: OutputRequest, mut render: RenderFn) -> Result<Self::Stream, OutputError> {
        let buf = self.buf.clone();
        self.inner.open(
            req,
            Box::new(move |out, t| {
                render(out, t);
                buf.lock().unwrap().extend_from_slice(out);
            }),
        )
    }
}

fn song(name: &str) -> Pcm {
    let dir = std::env::temp_dir().join(format!("lento-render-vs-live-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.wav"));
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: SR,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    for s in signal::stereo_pattern(SR, SECS) {
        w.write_sample(s).unwrap();
    }
    w.finalize().unwrap();
    open(&path).unwrap().decode(|_| {}).unwrap()
}

/// Live playback of the whole song; returns the interleaved capture.
fn live(pcm: &Pcm, p: &Params, start: Option<Time>) -> Vec<f32> {
    live_with(pcm, p, start, |_| {}, |_, _| false)
}

/// [`live`], with `setup` run after the song is attached and `tick` after each 10 ms step
/// of play (with the step's number; true: it changed something, settle again).
pub(super) fn live_with(
    pcm: &Pcm,
    p: &Params,
    start: Option<Time>,
    setup: impl FnOnce(&mut AudioPlayback<Capture>),
    mut tick: impl FnMut(&mut AudioPlayback<Capture>, u32) -> bool,
) -> Vec<f32> {
    let clock = Arc::new(ManualClock::default());
    let buf = Arc::new(Mutex::new(Vec::new()));
    let out = Capture {
        inner: NullOutput::new(clock.clone()),
        buf: buf.clone(),
    };
    let mut pb = AudioPlayback::new(out).unwrap();
    pb.set_params(p);
    pb.attach(pcm.clone()).unwrap();
    setup(&mut pb);
    // The first sound waits for a warmed stretcher (slow in debug builds).
    let mut events = settle(&mut pb);
    if let Some(t) = start {
        pb.seek(t);
        events.extend(settle(&mut pb));
    }
    let step = Duration::from_millis(10);
    // The session starts its stream (silent) right after the null driver thread is spawned,
    // so the t = 0 callback runs, and is captured, only if that thread lost the race: the
    // capture started one buffer early in one run and not the other (M5-17). Let the driver
    // pass t = 0, then keep only what plays from here on.
    clock.advance_and_settle(step, step);
    buf.lock().unwrap().clear();
    pb.play().unwrap();
    let mut ended = false;
    let mut after_end = 0;
    let mut steps = 0;
    while after_end < 60 {
        assert!(clock.now_ns() < 120_000_000_000, "playback never ended");
        clock.advance_and_settle(step, step);
        events.extend(settle(&mut pb));
        steps += 1;
        if tick(&mut pb, steps) {
            events.extend(settle(&mut pb));
        }
        for e in events.drain(..) {
            match e {
                PlaybackEvent::EndOfSong => ended = true,
                PlaybackEvent::Xrun { .. } => panic!("xrun"),
                _ => {}
            }
        }
        if ended {
            after_end += 1; // flush the latency and the limiter tail
        }
    }
    assert_eq!(underruns(&pb), 0, "the ring ran dry");
    drop(pb);
    // Not a tail expression: the guard must drop before `buf`.
    #[allow(clippy::let_and_return)]
    let captured = std::mem::take(&mut *buf.lock().unwrap());
    captured
}

/// Largest difference (dB) between the RMS envelopes of `r` and `a` (shifted by `lag`) over
/// 100 ms windows that are not near silence, and the window where it happens.
fn envelope_diff_db(r: &[f32], a: &[f32], lag: isize) -> (f64, usize) {
    const WIN: usize = 4800;
    let rms =
        |x: &[f32]| (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len() as f64).sqrt();
    let mut worst = (0.0f64, 0);
    for w in 0..r.len() / WIN {
        let (r0, a0) = (w * WIN, w as isize * WIN as isize + lag);
        let Ok(a0) = usize::try_from(a0) else {
            continue;
        };
        let (Some(rs), Some(asl)) = (r.get(r0..r0 + WIN), a.get(a0..a0 + WIN)) else {
            continue;
        };
        let (re, ae) = (rms(rs), rms(asl));
        if re < 0.003 {
            continue;
        }
        let d = (20.0 * (ae / re).log10()).abs();
        if d > worst.0 {
            worst = (d, w);
        }
    }
    worst
}

/// One case: settings plus the tolerances.
struct Case {
    name: &'static str,
    percent: f64,
    semitones: i32,
    quality: Quality,
    bypass: bool,
    /// Largest accepted waveform residual, dBFS (RMS of live - render after alignment).
    residual_dbfs: f64,
    /// Largest accepted difference of the 100 ms RMS envelopes, dB.
    envelope_db: f64,
}

// Measured on a debug build (worst channel; stable over repeated runs). The render runs
// Rubber Band in real-time mode with the same warmed stretcher, block grid and chain setup
// as playback (M1-07c), so the paths compute the same samples. Live play fades in over
// its first 5 ms of sound (`SPEC-PLAY-010` AC5, M1-15) and a whole-song render does not,
// so the reference gets the same ramp ([`play_fade_in`]); without it the fade alone
// leaves -44.5 dBFS (100 %).
//
// - Every case: -168 to -181 dBFS (float rounding: the same samples).
// - Range after a seek (below): -82 dBFS (the render's range fade is a raised cosine).
//
// (With studied offline mode, `Settings::offline_stretch`, the stretched cases measured
// -16 and -5 dBFS: same spectrum and envelope, different phase. That mode is opt-in.)
const CASES: &[Case] = &[
    Case {
        name: "100%",
        percent: 100.0,
        semitones: 0,
        quality: Quality::Best,
        bypass: false,
        residual_dbfs: -60.0,
        envelope_db: 0.1,
    },
    Case {
        name: "70% -2st best",
        percent: 70.0,
        semitones: -2,
        quality: Quality::Best,
        bypass: false,
        residual_dbfs: -60.0,
        envelope_db: 0.1,
    },
    Case {
        name: "70% fast",
        percent: 70.0,
        semitones: 0,
        quality: Quality::Fast,
        bypass: false,
        residual_dbfs: -60.0,
        envelope_db: 0.1,
    },
    Case {
        name: "bypass",
        percent: 70.0,
        semitones: -2,
        quality: Quality::Best,
        bypass: true,
        residual_dbfs: -60.0,
        envelope_db: 0.1,
    },
];

/// The callback's fade-in at play (`Render::copy`): the gain rises by 1/240 per frame
/// (5 ms at 48 kHz) from the first frame of sound.
pub(super) fn play_fade_in(interleaved: &mut [f32]) {
    let n = SR as usize / 200;
    for (k, frame) in interleaved
        .as_chunks_mut::<2>()
        .0
        .iter_mut()
        .take(n)
        .enumerate()
    {
        let g = (k + 1) as f32 / n as f32;
        frame.iter_mut().for_each(|v| *v *= g);
    }
}

/// Null-tests `rendered` against `captured` per channel; pushes the measurements to
/// `report` and anything over the `(residual dBFS, envelope dB)` limits to `failures`.
pub(super) fn compare(
    name: &str,
    rendered: &[f32],
    captured: &[f32],
    (residual_dbfs, envelope_db): (f64, f64),
    report: &mut Vec<String>,
    failures: &mut Vec<String>,
) {
    let mut worst = f64::MIN;
    let mut worst_env = 0.0f64;
    for ch in 0..2 {
        let r = signal::channel(rendered, 2, ch);
        let a = signal::channel(captured, 2, ch);
        let t = null_test(&r, &a, SR as usize).unwrap();
        report.push(format!(
            "{name} ch{ch}: lag {} corr {:.4} residual {:.1} dBFS ({:.1} dB rel)",
            t.lag, t.correlation, t.residual_dbfs, t.residual_db
        ));
        worst = worst.max(t.residual_dbfs);
        let (env_db, at) = envelope_diff_db(&r, &a, t.lag);
        report.push(format!(
            "{name} ch{ch}: envelope worst {env_db:.2} dB at window {at}"
        ));
        worst_env = worst_env.max(env_db);
    }
    if worst > residual_dbfs {
        failures.push(format!("{name}: {worst:.1} dBFS > {residual_dbfs}"));
    }
    if worst_env > envelope_db {
        failures.push(format!(
            "{name}: envelope {worst_env:.2} dB > {envelope_db}"
        ));
    }
}

#[test]
fn render_matches_live_playback() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut report = Vec::new();
    let mut failures = Vec::new();
    for (i, c) in CASES.iter().enumerate() {
        let (name, quality, bypass) = (c.name, c.quality, c.bypass);
        let (pct, st) = (c.percent, c.semitones);
        let pcm = song(&format!("c{i}"));
        let speed = Speed::from_percent(pct).value;
        let pitch = Pitch::from_parts(st, 0).value;
        let rendered = render(
            &pcm,
            &Settings {
                speed,
                pitch,
                quality,
                bypass,
                ..Settings::default()
            },
            &AtomicBool::new(false),
            &mut |_| {},
        )
        .unwrap();
        let mut rendered = rendered.samples;
        play_fade_in(&mut rendered);
        let captured = live(
            &pcm,
            &Params {
                speed,
                pitch,
                quality,
                bypass,
                ..Params::default()
            },
            None,
        );
        compare(
            name,
            &rendered,
            &captured,
            (c.residual_dbfs, c.envelope_db),
            &mut report,
            &mut failures,
        );
    }
    eprintln!("{}", report.join("\n"));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Range start vs seek: rendering from `range.start` matches live playback after a seek
/// to the same time (SPEC-EXP-001 AC2: the first sample is the range start).
#[test]
fn render_range_matches_live_playback_after_seek() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let pcm = song("seek");
    let from = Time::from_secs(0.8);
    let speed = Speed::from_percent(70.0).value;
    let pitch = Pitch::from_parts(-2, 0).value;
    let settings = Settings {
        speed,
        pitch,
        range: Some((from, None)),
        ..Settings::default()
    };
    let rendered = render(&pcm, &settings, &AtomicBool::new(false), &mut |_| {}).unwrap();
    let params = Params {
        speed,
        pitch,
        ..Params::default()
    };
    let captured = live(&pcm, &params, Some(from));
    // Leave out the render's 5 ms range-end fade (live ends on the natural song end).
    let keep = rendered.frames() - SR as usize / 10;
    for ch in 0..2 {
        let r = signal::channel(&rendered.samples, 2, ch);
        let a = signal::channel(&captured, 2, ch);
        let t = null_test(&r[..keep], &a, SR as usize).unwrap();
        eprintln!(
            "seek ch{ch}: lag {} residual {:.1} dBFS",
            t.lag, t.residual_dbfs
        );
        assert!(
            t.residual_dbfs <= -60.0,
            "ch{ch}: {:.1} dBFS",
            t.residual_dbfs
        );
        let (env_db, at) = envelope_diff_db(&r[..keep], &a, t.lag);
        assert!(
            env_db <= 0.1,
            "ch{ch}: envelope {env_db:.2} dB at window {at}"
        );
    }
}

/// EQ (preamp, some bands boosted and cut) with a channel mode or balance (SPEC-EXP-001 AC1
/// with effects): the render's `Settings::effects` against live playback with the same
/// settings in `Params`. Mono and left swap in a one-channel stretcher on both paths.
#[test]
fn render_with_effects_matches_live_playback() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut bands = [0.0f32; EQ_BANDS];
    bands[1] = 6.0;
    bands[3] = -9.0;
    bands[5] = 4.5;
    bands[8] = -6.0;
    let preamp_db = -3.0;
    // (name, speed %, semitones, channel mode, balance)
    let cases: &[(&str, f64, i32, ChannelMode, f32)] = &[
        ("eq + mono 70% -2st", 70.0, -2, ChannelMode::Mono, 0.0),
        ("eq + mono 100%", 100.0, 0, ChannelMode::Mono, 0.0),
        ("eq + left 85% +3st", 85.0, 3, ChannelMode::Left, 0.0),
        ("eq + balance 40 100%", 100.0, 0, ChannelMode::Stereo, 40.0),
    ];
    let mut report = Vec::new();
    let mut failures = Vec::new();
    for (i, &(name, pct, st, channel_mode, balance)) in cases.iter().enumerate() {
        let pcm = song(&format!("fx{i}"));
        let speed = Speed::from_percent(pct).value;
        let pitch = Pitch::from_parts(st, 0).value;
        let effects = Effects {
            eq_bands: bands,
            eq_preamp_db: preamp_db,
            channel_mode,
            balance,
            ..Effects::default()
        };
        let settings = Settings {
            speed,
            pitch,
            effects,
            ..Settings::default()
        };
        let mut rendered = render(&pcm, &settings, &AtomicBool::new(false), &mut |_| {})
            .unwrap()
            .samples;
        play_fade_in(&mut rendered);
        let params = Params {
            speed,
            pitch,
            eq: EqSettings {
                bands,
                preamp_db,
                bypass: false,
            },
            channel_mode,
            balance,
            ..Params::default()
        };
        let captured = live(&pcm, &params, None);
        compare(
            name,
            &rendered,
            &captured,
            (-60.0, 0.1),
            &mut report,
            &mut failures,
        );
    }
    eprintln!("{}", report.join("\n"));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
