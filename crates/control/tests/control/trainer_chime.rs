// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)]
//! SPEC-TRAIN-002 AC4 (M5-10): the trainer chime is heard when a ramp reaches its target,
//! driven the way the window and the terminal player drive it (`TrainerDriver::observe`,
//! `take_chime`, `trainer_ui::chime`) against a live engine on the null backend. The
//! output is captured and the 880 Hz chime is looked for in it, over a loud 220 Hz song at
//! 44.1 kHz (the limiter works on the mix).

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use lento_audio_out::{
    AudioOutput, ManualClock, NullOutput, NullStream, OutputError, OutputRequest, RenderFn,
};
use lento_control::session::apply;
use lento_control::{TrainerDriver, new_view, trainer_ui};
use lento_engine::{
    AudioPlayback, Command, Engine, EngineConfig, Event, PlayState, TrainerSettings,
};
use lento_session::Session;
use lento_types::{Pitch, Speed};

const SR: u32 = 44_100;

/// `NullOutput` that also records every callback buffer.
struct Capture {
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

fn loud_wav(p: &std::path::Path, secs: u32) {
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: SR,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let mut w = hound::WavWriter::create(p, spec).unwrap();
    for i in 0..SR * secs {
        let x = (0.95
            * (std::f64::consts::TAU * 220.0 * f64::from(i) / f64::from(SR)).sin()
            * 32767.0) as i16;
        w.write_sample(x).unwrap();
        w.write_sample(x).unwrap();
    }
    w.finalize().unwrap();
}

/// The largest 880 Hz amplitude (Goertzel) over 20 ms windows of the left channel.
fn chime_level(stereo: &[f32]) -> f32 {
    let left: Vec<f32> = stereo.iter().step_by(2).copied().collect();
    let n = (SR / 50) as usize;
    let w = std::f64::consts::TAU * 880.0 / f64::from(SR);
    left.chunks_exact(n)
        .map(|c| {
            let (mut s1, mut s2) = (0.0f64, 0.0f64);
            for x in c {
                let s0 = f64::from(*x) + 2.0 * w.cos() * s1 - s2;
                (s2, s1) = (s1, s0);
            }
            let p = s1 * s1 + s2 * s2 - 2.0 * w.cos() * s1 * s2;
            (2.0 * p.sqrt() / n as f64) as f32
        })
        .fold(0.0, f32::max)
}

#[test]
fn a_ramp_reaching_its_target_plays_the_chime() {
    let d = tempfile::tempdir().unwrap();
    let path = d.path().join("song.wav");
    loud_wav(&path, 8);
    let clock = Arc::new(ManualClock::default());
    let buf = Arc::new(Mutex::new(Vec::new()));
    let out = Capture {
        inner: NullOutput::new(clock.clone()),
        buf: buf.clone(),
    };
    let pb = AudioPlayback::new(out).unwrap();
    let (engine, events) = Engine::with_playback(EngineConfig::default(), pb).unwrap();
    engine.send(Command::Load { path });
    let end = Instant::now() + Duration::from_secs(20);
    while !matches!(events.recv_deadline(end).unwrap(), Event::Decoded { .. }) {}

    let mut v = new_view(Session::default(), Speed::NORMAL, Pitch::ZERO);
    v.duration = 8.0;
    v.session.id.fast_id = Some("chime".into());
    let send = |v: &mut lento_control::View, c: Command| {
        v.note_sent(&c);
        engine.send(c);
    };
    let c = v.set_region(1.0, 1.5);
    send(&mut v, c);
    // Two steps of one pass each: the target is reached at the second wrap.
    v.aux.pr.trainer = TrainerSettings::new(
        Speed::from_percent(90.0).value,
        Speed::from_percent(100.0).value,
        5.0,
        1,
    );
    let mut driver = TrainerDriver::default();
    assert!(driver.opts.chime, "the chime is on by default");
    for c in driver.start(&mut v) {
        send(&mut v, c);
    }

    let step = Duration::from_millis(10);
    let (mut chimes, mut reached_at) = (0, None);
    let deadline = Instant::now() + Duration::from_secs(60);
    for i in 0..600 {
        assert!(Instant::now() < deadline, "too slow");
        std::thread::sleep(Duration::from_millis(5));
        clock.advance_and_settle(step, step);
        while let Ok(e) = events.try_recv() {
            apply(e, &mut v);
        }
        for c in driver.observe(&mut v) {
            send(&mut v, c);
        }
        while driver.take_chime() {
            chimes += 1;
            reached_at.get_or_insert(i);
            assert_eq!(engine.snapshot().state, PlayState::Playing);
            send(&mut v, trainer_ui::chime());
        }
        // Half a second of audio after the chime was sent.
        if reached_at.is_some_and(|r| i > r + 50) {
            break;
        }
    }
    assert_eq!(chimes, 1, "the driver saw the target once");
    drop(engine);
    let captured = std::mem::take(&mut *buf.lock().unwrap());
    let level = chime_level(&captured);
    // The chime is a 0.2 sine (about 0.17 under the limiter); without it, about 0.02.
    assert!(level > 0.1, "chime level {level}");
}
