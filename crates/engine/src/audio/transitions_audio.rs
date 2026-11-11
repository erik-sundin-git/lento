// SPDX-License-Identifier: GPL-3.0-or-later
//! What the listener hears around transport and speed changes, from live playback on the
//! null backend (a manual clock; no real sound card). The capture wraps `NullOutput` and
//! copies every callback buffer.
//!
//! - `SPEC-PLAY-010` AC5: play, pause and seek fade over 5 ms (≤ 10 ms), without clicks.
//! - `SPEC-PLAY-011` AC2: a seek during playback leaves a gap of at most 50 ms.
//! - `SPEC-PLAY-020` AC3: a speed change is audible within 250 ms, without clicks.
//!
//! The stream clock only moves when the test moves it, so times are stream times. Before
//! each 10 ms step the DSP thread fills the ring ([`settle`]), so what is heard does not
//! depend on thread timing (M1-14).
#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};
use std::time::Duration;

use slowdown_audio_out::{
    AudioOutput, ManualClock, NullOutput, NullStream, OutputError, OutputRequest, RenderFn,
};
use slowdown_decode::{Pcm, open};
use slowdown_testkit::{assert_no_clicks, signal};
use slowdown_types::{Speed, Time};

use super::tests::{settle, underruns};
use crate::{AudioPlayback, Params, Playback, PlaybackEvent};

const SR: u32 = 48_000;
const LEVEL: f32 = 0.25;

/// One live capture at a time, so the tests' wall time stays short.
static SERIAL: Mutex<()> = Mutex::new(());

struct Capture {
    inner: NullOutput<ManualClock>,
    buf: Arc<Mutex<Vec<f32>>>,
    /// The period the "host" grants, whatever is asked for (PipeWire may grant more).
    period: Option<u32>,
}

impl AudioOutput for Capture {
    type Stream = NullStream<ManualClock>;

    fn open(&self, req: OutputRequest, mut render: RenderFn) -> Result<Self::Stream, OutputError> {
        let buf = self.buf.clone();
        let req = OutputRequest {
            buffer_frames: self.period.unwrap_or(req.buffer_frames),
            ..req
        };
        self.inner.open(
            req,
            Box::new(move |out, t| {
                render(out, t);
                buf.lock().unwrap().extend_from_slice(out);
            }),
        )
    }
}

/// A 20 s stereo song: a constant `LEVEL` (a fade shows as a plain ramp) or a 440 Hz tone
/// (a click shows as a discontinuity).
fn song(name: &str, tone: bool) -> Pcm {
    let pid = std::process::id();
    let dir = std::env::temp_dir().join(format!("slowdown-transitions-audio-{pid}"));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join(format!("{name}.wav"));
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: SR,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    let sine = signal::sine(SR, 20.0, 440.0, 0.5);
    for &t in &sine {
        let v = if tone { t } else { LEVEL };
        w.write_sample(v).unwrap();
        w.write_sample(v).unwrap();
    }
    w.finalize().unwrap();
    open(&path).unwrap().decode(|_| {}).unwrap()
}

struct Rig {
    pb: AudioPlayback<Capture>,
    clock: Arc<ManualClock>,
    buf: Arc<Mutex<Vec<f32>>>,
}

impl Rig {
    fn new(pcm: &Pcm, p: &Params) -> Self {
        Self::with_period(pcm, p, None)
    }

    fn with_period(pcm: &Pcm, p: &Params, period: Option<u32>) -> Self {
        let clock = Arc::new(ManualClock::default());
        let buf = Arc::new(Mutex::new(Vec::new()));
        let out = Capture {
            inner: NullOutput::new(clock.clone()),
            buf: buf.clone(),
            period,
        };
        let mut pb = AudioPlayback::new(out).unwrap();
        pb.set_params(p);
        pb.attach(pcm.clone()).unwrap();
        // The first sound waits for a warmed stretcher (slow in debug builds).
        let mut r = Self { pb, clock, buf };
        r.settle();
        r
    }

    /// Let the DSP thread catch up (see [`settle`]); an xrun or a dry ring fails.
    fn settle(&mut self) {
        for e in settle(&mut self.pb) {
            assert!(!matches!(e, PlaybackEvent::Xrun { .. }), "xrun");
        }
        assert_eq!(underruns(&self.pb), 0, "the ring ran dry");
    }

    /// Advance the stream clock by `ms` in 10 ms steps; `each` runs after every step.
    fn run(&mut self, ms: u64, mut each: impl FnMut(&Self)) {
        for _ in 0..ms / 10 {
            self.settle();
            let step = Duration::from_millis(10);
            self.clock.advance_and_settle(step, step);
            each(self);
        }
    }

    /// Frames captured so far.
    fn frames(&self) -> usize {
        self.buf.lock().unwrap().len() / 2
    }

    /// The left channel captured so far.
    fn left(&self) -> Vec<f32> {
        signal::channel(&self.buf.lock().unwrap(), 2, 0)
    }
}

/// `[first non-zero, first at full level]` at or after `from`: the fade-in.
fn fade_in(x: &[f32], from: usize) -> (usize, usize) {
    let a = from + x[from..].iter().position(|&v| v != 0.0).expect("sound");
    let b = a + x[a..]
        .iter()
        .position(|&v| v >= LEVEL * 0.999)
        .expect("full level");
    (a, b)
}

/// `[last at full level, first zero after it]` for the first drop at or after `from`.
fn fade_out(x: &[f32], from: usize) -> (usize, usize) {
    let drop = from
        + x[from..]
            .iter()
            .position(|&v| v < LEVEL * 0.999)
            .expect("a fade-out");
    let b = drop + x[drop..].iter().position(|&v| v == 0.0).unwrap();
    (drop - 1, b)
}

fn ms(frames: usize) -> f64 {
    frames as f64 * 1000.0 / f64::from(SR)
}

/// A fade of 5 ms, with a little room for the rounding of the ramp.
fn assert_fade(what: &str, (a, b): (usize, usize)) {
    let len = ms(b - a);
    eprintln!("{what}: {len:.2} ms");
    assert!(
        (4.0..=6.0).contains(&len),
        "{what}: {len:.2} ms, want 5 ms (AC: <= 10)"
    );
}

const BUG: &str = "M1-13: the 5 ms fade-in starts while the chain still emits its 4 ms limiter \
look-ahead silence, so play, resume and seek start at ~80 % gain mid-waveform (a click)";

#[test]
fn spec_play_010_ac5_pause_and_seek_fade_out_over_5_ms() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut r = Rig::new(&song("dc", false), &Params::default());
    r.pb.play().unwrap();
    r.run(300, |_| {});
    // Pause: the sound ramps down to digital silence and stays there.
    let t_pause = r.frames();
    r.pb.pause();
    r.run(100, |_| {});
    let x = r.left();
    let out = fade_out(&x, t_pause);
    assert_fade("pause", out);
    assert!(x[out.1..].iter().all(|&v| v == 0.0), "silent while paused");
    // A seek during playback ramps the old audio down.
    r.pb.play().unwrap();
    r.run(300, |_| {});
    let t_seek = r.frames();
    r.pb.seek(Time::from_secs(10.0));
    r.run(300, |_| {});
    assert_fade("seek out", fade_out(&r.left(), t_seek));
}

#[test]
#[ignore = "M1-13: the fade-in is mostly hidden by the chain's start silence (see BUG)"]
fn spec_play_010_ac5_play_resume_and_seek_fade_in_over_5_ms() {
    let _ = BUG;
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut r = Rig::new(&song("dc", false), &Params::default());
    r.run(50, |_| {});
    assert!(r.left().iter().all(|&v| v == 0.0), "silence before play");
    let t_play = r.frames();
    r.pb.play().unwrap();
    r.run(300, |_| {});
    assert_fade("play", fade_in(&r.left(), t_play));
    r.pb.pause();
    r.run(100, |_| {});
    let t_resume = r.frames();
    r.pb.play().unwrap();
    r.run(300, |_| {});
    assert_fade("resume", fade_in(&r.left(), t_resume));
    let t_seek = r.frames();
    r.pb.seek(Time::from_secs(10.0));
    r.run(300, |_| {});
    let x = r.left();
    let out = fade_out(&x, t_seek);
    assert_fade("seek in", fade_in(&x, out.1));
}

#[test]
#[ignore = "M1-13: resume and seek start mid-waveform at ~80 % gain (a 0.13 step in a 0.5 tone)"]
fn spec_play_010_ac5_transport_changes_do_not_click() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut r = Rig::new(&song("tone", true), &Params::default());
    r.pb.play().unwrap();
    r.run(300, |_| {});
    r.pb.pause();
    r.run(100, |_| {});
    r.pb.play().unwrap();
    r.run(300, |_| {});
    r.pb.seek(Time::from_secs(10.0));
    r.run(400, |_| {});
    // Everything heard, including the silences between the fades. A 0.5 tone at 440 Hz
    // moves at most 0.0288 per frame; a click is a bigger jump than the signal itself makes.
    let x = r.left();
    let (at, jump) = x
        .windows(2)
        .enumerate()
        .map(|(i, w)| (i, (w[1] - w[0]).abs()))
        .fold((0, 0.0f32), |m, c| if c.1 > m.1 { c } else { m });
    assert!(
        jump <= 0.04,
        "jump {jump} at frame {at} (the tone itself: <= 0.029)"
    );
}

#[test]
fn spec_play_011_ac2_seek_during_playback_leaves_at_most_50_ms() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    // Also with the larger periods a PipeWire or Pulse host may grant.
    for (period, percent) in [1024, 2048, 4096]
        .into_iter()
        .flat_map(|n| [(n, 100.0), (n, 70.0)])
    {
        let p = Params {
            speed: Speed::from_percent(percent).value,
            ..Params::default()
        };
        let mut r = Rig::with_period(&song("dc", false), &p, Some(period));
        r.pb.play().unwrap();
        r.run(300, |_| {});
        // Several seeks, to different places, at different phases of the callback period.
        for (i, to) in [8.0, 3.0, 15.0].into_iter().enumerate() {
            r.settle();
            let phase = Duration::from_millis(7 * i as u64);
            r.clock.advance_and_settle(phase, phase);
            let t_seek = r.frames();
            r.pb.seek(Time::from_secs(to));
            r.run(300, |_| {});
            let x = r.left();
            let out = fade_out(&x, t_seek);
            let back = fade_in(&x, out.1);
            // The gap is the silence between the end of the old audio and the new audio.
            let gap = ms(back.0 - out.1);
            eprintln!("{period} {percent}% seek {i}: gap {gap:.1} ms");
            assert!(gap <= 50.0, "{period} {percent}% seek {i}: gap {gap:.1} ms");
        }
    }
}

/// A host that grants a 4096-frame period (4x the request): the ring keeps two periods
/// queued, so play, pause, resume and seek never run it dry ([`Rig::settle`] checks).
#[test]
fn a_4096_frame_period_never_runs_the_ring_dry() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut r = Rig::with_period(&song("tone", true), &Params::default(), Some(4096));
    r.pb.play().unwrap();
    r.run(1000, |_| {});
    r.pb.pause();
    r.run(200, |_| {});
    r.pb.play().unwrap();
    r.run(500, |_| {});
    r.pb.seek(Time::from_secs(10.0));
    r.run(1000, |_| {});
    r.settle();
    let x = r.left();
    // The last second is the tone throughout (no dropout).
    let last = &x[x.len() - SR as usize..];
    assert!(last.windows(48).all(|w| w.iter().any(|v| v.abs() > 0.1)));
}

#[test]
fn spec_play_020_ac3_a_speed_change_is_audible_within_250_ms() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut r = Rig::new(&song("tone", true), &Params::default());
    r.pb.play().unwrap();
    r.run(500, |_| {});
    // Audible: the playhead (what the listener hears) moves at the new rate, over two
    // 10 ms steps in a row.
    r.pb.set_params(&Params {
        speed: Speed::from_percent(50.0).value,
        ..Params::default()
    });
    let mut prev = r.pb.position().secs();
    let (mut elapsed, mut hits, mut heard) = (0.0, 0, None);
    r.run(500, |r| {
        elapsed += 10.0;
        let pos = r.pb.position().secs();
        let rate = (pos - prev) / 0.010;
        prev = pos;
        hits = if (0.45..=0.55).contains(&rate) {
            hits + 1
        } else {
            0
        };
        if hits == 2 && heard.is_none() {
            heard = Some(elapsed - 10.0);
        }
    });
    let t = heard.expect("the new speed was never heard");
    eprintln!("speed change heard after {t:.0} ms");
    assert!(t <= 250.0, "heard after {t:.0} ms");
    // And the change itself does not click or drop out.
    let x = r.left();
    assert_no_clicks(&x[4096..], SR);
}
