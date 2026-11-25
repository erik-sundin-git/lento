// SPDX-License-Identifier: GPL-3.0-or-later
//! Effect settings in live playback (M4-08): each one changes what is heard, the matrix
//! swaps in a one-channel engine (`SPEC-PLAY-052` AC3), the limiter reports its gain
//! reduction, and none of it allocates on the real-time threads (`SPEC-DSP-002` AC2).
#![allow(clippy::unwrap_used)]

use lento_decode::{Pcm, open};
use lento_testkit::signal;
use lento_types::Quality;

use super::rt::{self, ToDsp};
use super::rt_tests::{Pipes, key, params, song};
use super::transitions_audio::Rig;
use super::worker::{self, Key};
use super::*;
use crate::{ChannelMode, EqSettings};
use lento_dsp::stretch::Stretcher;

const SR: u32 = 48_000;

/// A 20 s stereo song: 440 Hz at 0.5 on the left, 1 kHz at 0.25 on the right.
fn two_tones() -> Pcm {
    let dir = std::env::temp_dir().join(format!("lento-fx-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("two-tones.wav");
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: SR,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    let l = signal::sine(SR, 20.0, 440.0, 0.5);
    let r = signal::sine(SR, 20.0, 1000.0, 0.25);
    for (a, b) in l.iter().zip(&r) {
        w.write_sample(*a).unwrap();
        w.write_sample(*b).unwrap();
    }
    w.finalize().unwrap();
    open(&path).unwrap().decode(|_| {}).unwrap()
}

/// The low half of `Shared::wanted`: the engine channels the chain asks for (0: none).
fn wanted(shared: &rt::Shared) -> u64 {
    shared.wanted.load(Ordering::Acquire) & 0xffff_ffff
}

/// The last 100 ms of what was heard, per ear.
fn heard(r: &Rig) -> (Vec<f32>, Vec<f32>) {
    let buf = r.buf.lock().unwrap();
    let tail = &buf[buf.len() - 2 * (SR as usize / 10)..];
    (signal::channel(tail, 2, 0), signal::channel(tail, 2, 1))
}

fn rms(x: &[f32]) -> f64 {
    (x.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / x.len() as f64).sqrt()
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, v| m.max(v.abs()))
}

fn db(ratio: f64) -> f64 {
    20.0 * ratio.log10()
}

/// Every effect command changes what the null backend captures, with no xrun or dry
/// ring (`Rig::settle` checks), through a seek and the one-channel engine swap.
#[test]
fn effect_settings_change_what_is_heard() {
    let pcm = two_tones();
    let mut p = params(80.0);
    let mut r = Rig::new(&pcm, &p);
    r.pb.play().unwrap();
    let set = |r: &mut Rig, p: &Params| {
        r.pb.set_params(p);
        r.run(500, |_| {});
        heard(r)
    };
    let (l0, r0) = set(&mut r, &p);
    assert!((rms(&l0) - 0.354).abs() < 0.03 && (rms(&r0) - 0.177).abs() < 0.02);
    // Left: both ears hear L, from a one-channel engine (equal ears, the full one retired).
    let retired = r.pb.session.as_ref().unwrap().retired;
    p.channel_mode = ChannelMode::Left;
    let (l, rr) = set(&mut r, &p);
    assert!(l.iter().zip(&rr).all(|(a, b)| a == b), "ears differ");
    assert!(db(rms(&l) / rms(&l0)).abs() < 0.5);
    let s = r.pb.session.as_ref().unwrap();
    assert_eq!(wanted(&s.shared), 0, "no engine asked for");
    assert!(s.retired > retired, "the stereo engine was retired");
    // A seek builds a new chain with the same settings.
    r.pb.seek(lento_types::Time::from_secs(5.0));
    let (l, rr) = set(&mut r, &p);
    assert!(l.iter().zip(&rr).all(|(a, b)| a == b) && rms(&l) > 0.3);
    // Balance −100 in stereo is the left channel too (`SPEC-PLAY-051`).
    (p.channel_mode, p.balance) = (ChannelMode::Stereo, -100.0);
    let (_, rr) = set(&mut r, &p);
    assert!(db(rms(&rr) / rms(&l0)).abs() < 0.5, "right ear plays L");
    // EQ: +6 dB at 1 kHz lifts the right tone by 6 dB (`SPEC-DSP-010` AC5).
    p.balance = 0.0;
    p.eq.bands[5] = 6.0;
    let (_, rr) = set(&mut r, &p);
    assert!((db(rms(&rr) / rms(&r0)) - 6.0).abs() < 0.5);
    p.eq = EqSettings {
        bypass: true,
        ..p.eq
    };
    let (_, rr) = set(&mut r, &p);
    assert!(db(rms(&rr) / rms(&r0)).abs() < 0.2, "EQ bypass plays flat");
    // +12 dB: the limiter holds −1 dBFS and reports its gain reduction; off, a hard clamp.
    p.volume_db = 12.0;
    let (l, _) = set(&mut r, &p);
    assert!(peak(&l) <= 0.892, "{}", peak(&l));
    assert!(r.pb.take_gain_reduction_db() > 6.0);
    p.limiter = false;
    let (l, _) = set(&mut r, &p);
    assert_eq!(peak(&l), 1.0);
}

/// `SPEC-DSP-002` AC2: effect changes, a one-channel swap, a seek into a one-channel
/// chain and the meter allocate nothing in the DSP step or the callback.
#[test]
fn effect_changes_do_not_allocate() {
    let Some(pcm) = song() else { return };
    let p = params(80.0);
    let left = Params {
        channel_mode: ChannelMode::Left,
        ..p
    };
    let mut t = Pipes::new(&p);
    let mono = Key {
        channels: 1,
        ..key(Quality::Best)
    };
    let first = rt::live(&pcm, 0.0, worker::build(key(Quality::Best)).unwrap(), &p, 1);
    let one = worker::build(mono).unwrap();
    let mut seek = rt::live(
        &pcm,
        4.0,
        worker::build(key(Quality::Best)).unwrap(),
        &left,
        2,
    );
    let st = stepped::Stepped::new(worker::build(mono).unwrap(), true);
    assert!(seek.chain.swap_stretcher(st).is_ok());
    t.shared.playing.store(true, Ordering::Release);
    t.seek(first);
    for _ in 0..4 {
        t.callback();
    }
    let (mut one, mut seek) = (Some(one), Some(seek));
    let mut asked = Vec::with_capacity(3);
    let mut formant = false;
    let mut eq = p.eq;
    eq.bands[3] = 9.0;
    let (_, allocs) = lento_testkit::rt::count_allocs(|| {
        for i in 0..260 {
            match i {
                10 => t.shared.set_params(&Params { eq, ..p }),
                20 => t.shared.set_params(&Params { balance: 40.0, ..p }),
                40 => t.shared.set_params(&left),
                50 => asked.push(wanted(&t.shared)),
                60 => drop(t.p.to_dsp.push(ToDsp::Swap(one.take().unwrap()))),
                120 => asked.push(wanted(&t.shared)),
                130 => t.shared.set_params(&Params {
                    volume_db: 12.0,
                    eq: EqSettings { bypass: true, ..eq },
                    mono: true,
                    ..left
                }),
                160 => t.shared.set_params(&Params {
                    limiter: false,
                    ..left
                }),
                // M4-13b: formant preservation on the playing (one-channel) engine.
                170 => t.shared.set_params(&Params {
                    formant: true,
                    pitch: lento_types::Pitch::from_cents(500).value,
                    ..left
                }),
                190 => {
                    formant =
                        t.p.dsp
                            .live()
                            .unwrap()
                            .chain
                            .stretcher()
                            .formant_preserved()
                }
                200 => t.seek(seek.take().unwrap()),
                230 => t.shared.set_params(&p),
                250 => asked.push(wanted(&t.shared)),
                _ => {}
            }
            t.callback();
        }
    });
    assert_eq!(allocs, 0);
    assert_eq!(asked, [1, 0, 2], "one channel, swapped, stereo again");
    assert!(formant, "SPEC-PLAY-030 AC6");
    assert!(f32::from_bits(t.shared.gr.load(Ordering::Relaxed)) > 0.0);
    while t.p.trash.pop().is_ok() {}
}

/// M4-08 review: at −40 dB a seek's first 30 ms never exceed the steady level (a new chain
/// used to glide from 0 dB over 20 ms, a blip at low volume).
#[test]
fn a_seek_at_low_volume_does_not_blip() {
    let pcm = super::transitions_audio::song("quiet-seek", false);
    let p = Params {
        volume_db: -40.0,
        ..params(80.0)
    };
    let mut r = Rig::new(&pcm, &p);
    r.pb.play().unwrap();
    r.run(300, |_| {});
    let steady = peak(&heard(&r).0);
    let at = r.buf.lock().unwrap().len();
    r.pb.seek(lento_types::Time::from_secs(5.0));
    r.run(300, |_| {});
    let buf = r.buf.lock().unwrap();
    let after = peak(&buf[at..]);
    assert!(steady > 0.0 && after <= steady * 1.01, "{after} > {steady}");
}
