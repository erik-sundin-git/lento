// SPDX-License-Identifier: GPL-3.0-or-later
//! Effect commands (M4-08): clamped, echoed with `ParamsChanged` in the order sent, in
//! the snapshot; the limiter's gain reduction at +12 dB (`SPEC-DSP-030` AC4,
//! `SPEC-PLAY-050` AC1). What they do to the audio is tested in `src/audio/fx_tests.rs`.
#![allow(clippy::unwrap_used)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use lento_audio_out::{ManualClock, NullOutput};
use lento_engine::{
    AudioPlayback, ChannelMode, Command, EQ_BANDS, Engine, EngineConfig, EngineWarning, Event,
    Params, PlayState,
};

fn params_and_warnings(events: &lento_engine::Receiver<Event>, n: usize) -> (Vec<Params>, usize) {
    let (mut params, mut warned) = (Vec::new(), 0);
    let deadline = Instant::now() + Duration::from_secs(10);
    while params.len() < n {
        match events.recv_deadline(deadline).expect("event in time") {
            Event::ParamsChanged(p) => params.push(p),
            Event::Warning(EngineWarning::Clamped(_)) => warned += 1,
            _ => {}
        }
    }
    (params, warned)
}

#[test]
fn effect_commands_are_clamped_and_echoed_in_order() {
    let (engine, events) = Engine::new(EngineConfig::default()).unwrap();
    let commands = [
        Command::SetEq { band: 5, db: 3.3 },
        Command::SetEq { band: 0, db: 20.0 },
        Command::SetEqPreamp(-20.0),
        Command::SetEqBypass(true),
        Command::SetChannelMode(ChannelMode::Right),
        Command::SetBalance(f32::NAN),
        Command::SetBalance(-30.0),
        Command::SetMonoProcessing(true),
        Command::SetLimiter(false),
        Command::SetVolume(15.0),
        Command::SetVolume(6.0),
        Command::SetEqBands {
            bands: [1.0; EQ_BANDS],
            preamp_db: -2.0,
        },
    ];
    for c in commands {
        engine.send(c);
    }
    let (got, warned) = params_and_warnings(&events, 12);
    assert_eq!(warned, 4, "band 0, preamp, NaN balance, volume");
    let eq: Vec<_> = got.iter().map(|p| (p.eq.bands[5], p.eq.bands[0])).collect();
    assert_eq!(eq[..2], [(3.5, 0.0), (3.5, 12.0)]);
    assert_eq!(got[2].eq.preamp_db, -12.0);
    assert!(got[3].eq.bypass && got[11].eq.bypass, "kept by SetEqBands");
    assert_eq!(got[4].channel_mode, ChannelMode::Right);
    let balance: Vec<_> = got[5..7].iter().map(|p| p.balance).collect();
    assert_eq!(balance, [0.0, -30.0]);
    assert!(got[7].mono && !got[8].limiter);
    let volume: Vec<_> = got[9..11].iter().map(|p| p.volume_db).collect();
    assert_eq!(volume, [12.0, 6.0]);
    assert_eq!(
        (got[11].eq.bands, got[11].eq.preamp_db),
        ([1.0; EQ_BANDS], -2.0)
    );
    // A band past the last is rejected; the snapshot has the last settings.
    engine.send(Command::SetEq {
        band: EQ_BANDS,
        db: 1.0,
    });
    let e = events.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(
        matches!(e, Event::Warning(EngineWarning::Rejected { .. })),
        "{e:?}"
    );
    assert_eq!(engine.snapshot().params, got[11]);
}

/// A full-scale sine at +12 dB: the snapshot shows the limiter's gain reduction and the
/// clip light; back at 0 dB the meter falls to 0.
#[test]
fn snapshot_shows_the_gain_reduction_at_plus_12_db() {
    let dir = std::env::temp_dir().join(format!("lento-gr-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("loud.wav");
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 48_000,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    for s in lento_testkit::signal::sine(48_000, 5.0, 440.0, 0.5) {
        w.write_sample(s).unwrap();
    }
    w.finalize().unwrap();
    let clock = Arc::new(ManualClock::default());
    let pb = AudioPlayback::new(NullOutput::new(clock.clone())).unwrap();
    let (engine, events) = Engine::with_playback(EngineConfig::default(), pb).unwrap();
    engine.send(Command::SetVolume(12.0));
    engine.send(Command::Load { path });
    let deadline = Instant::now() + Duration::from_secs(20);
    while !matches!(events.recv_deadline(deadline), Ok(Event::Decoded { .. })) {}
    engine.send(Command::Play);
    let mut seen = 0.0f32;
    while seen < 6.0 {
        assert!(Instant::now() < deadline, "no gain reduction: {seen} dB");
        std::thread::sleep(Duration::from_millis(3));
        let step = Duration::from_millis(10);
        clock.advance_and_settle(step, step);
        seen = seen.max(engine.snapshot().limiter_gr_db);
    }
    assert_eq!(engine.snapshot().state, PlayState::Playing);
    // 0.5 × 4 = +6 dBFS against the −1 dBFS ceiling: about 7 dB.
    assert!(seen < 7.5, "{seen}");
    engine.send(Command::SetVolume(0.0));
    while engine.snapshot().limiter_gr_db > 0.0 {
        assert!(Instant::now() < deadline, "the meter never fell");
        std::thread::sleep(Duration::from_millis(5));
        clock.advance_and_settle(Duration::from_millis(10), Duration::from_millis(10));
    }
}
