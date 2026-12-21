// SPDX-License-Identifier: GPL-3.0-or-later
//! `SPEC-DSP-041` in live playback: the stems' mix through the one chain. Levels reach the
//! DSP thread lock-free and allocation-free, and a seek carries the one mix over (AC2);
//! changes glide without clicks and song ↔ stems switch (AC4); the neutral mix plays the
//! song within the stems' 16-bit rounding (AC5); export with a mix equals live playback
//! (AC6: the `SPEC-EXP-001` AC1 test with a stem mix). Stem counts are 3 and 5, never a
//! fixed four. Signals are generated.
#![allow(clippy::unwrap_used)]

use std::sync::atomic::{AtomicBool, Ordering};

use lento_decode::Pcm;
use lento_dsp::StemMix;
use lento_render::{Settings, mix_stems, render};
use lento_stems::{FakeSeparator, StemSeparator};
use lento_testkit::{assert_no_alloc, assert_no_clicks, null_test, signal};
use lento_types::{Quality, Speed, StemLevel, Time};

use super::looping::Input;
use super::render_vs_live::{SERIAL, SR, compare, live_with, play_fade_in};
use super::rt::{self, ToDsp};
use super::rt_tests::{Pipes, key, params};
use super::worker;
use crate::{Params, Playback, StemTracks};

/// One stereo sine per stem, `amp` each.
fn sine_stems(freqs: &[f64], secs: f64, amp: f32) -> Vec<Vec<f32>> {
    let stereo = |f| {
        signal::sine(SR, secs, f, amp)
            .iter()
            .flat_map(|&v| [v, v])
            .collect()
    };
    freqs.iter().map(|&f| stereo(f)).collect()
}

fn refs(stems: &[Vec<f32>]) -> Vec<&[f32]> {
    stems.iter().map(Vec::as_slice).collect()
}

fn pcm_of(samples: &[f32]) -> Pcm {
    Pcm::from_interleaved(SR, 2, samples).unwrap()
}

/// `n` stems of `pcm` from the fake separator (they sum exactly to it).
fn fake(pcm: &Pcm, n: usize) -> Vec<Vec<f32>> {
    let stems = FakeSeparator::new(n).separate(pcm, &|_| {}, &AtomicBool::new(false));
    let stems = stems.unwrap().into_vec();
    stems.into_iter().map(|s| s.pcm.samples).collect()
}

fn tracks(stems: &[Vec<f32>]) -> StemTracks {
    StemTracks::new(&refs(stems), SR, 2).unwrap()
}

fn level(gain_db: f32, mute: bool, solo: bool) -> StemLevel {
    StemLevel {
        gain_db,
        mute,
        solo,
    }
}

/// RMS of the left channel over `[from, to)` seconds of an interleaved stereo capture.
fn rms(x: &[f32], from: f64, to: f64) -> f64 {
    let l = signal::channel(x, 2, 0);
    let w = &l[(from * f64::from(SR)) as usize..(to * f64::from(SR)) as usize];
    (w.iter().map(|v| f64::from(*v).powi(2)).sum::<f64>() / w.len() as f64).sqrt()
}

/// AC2: level messages and a seek that carries the mix into the new chain (one mix, moved,
/// never copied) run on the DSP step without allocating.
#[test]
fn stem_levels_and_a_seek_with_stems_never_allocate() {
    let stems = sine_stems(&[220.0, 440.0, 660.0], 2.0, 0.2);
    let pcm = pcm_of(&stems[0]);
    let p = params(100.0);
    let mut t = Pipes::new(&p);
    let mix = StemMix::from_f32(&refs(&stems), SR, 2).unwrap();
    let st = worker::build(key(Quality::Best)).unwrap();
    t.seek(rt::live_with(&pcm, Some(Input::Stems(mix)), 0.0, st, &p, 1));
    t.shared.playing.store(true, Ordering::Release);
    for _ in 0..4 {
        t.callback();
    }
    let st = worker::build(key(Quality::Best)).unwrap();
    let next = rt::live_with(&pcm, Some(Input::Carry), 0.5, st, &p, 2);
    assert_no_alloc(|| {
        assert!(
            t.p.to_dsp
                .push(ToDsp::Stem(1, level(-6.0, true, false)))
                .is_ok()
        );
        t.seek(next);
        assert!(
            t.p.to_dsp
                .push(ToDsp::Stem(2, level(0.0, false, true)))
                .is_ok()
        );
        for _ in 0..4 {
            t.callback();
        }
    });
    let live = t.p.dsp.live_mut().unwrap();
    assert_eq!(live.generation, 2);
    let m = live.chain.source_mut().stems_mut();
    let m = m.expect("the seek carried the mix over");
    assert!(m.muted(1) && m.soloed(2) && !m.muted(0));
    assert_eq!(m.gain_db(1), Some(-6.0));
}

/// M5-16: the mix the engine plays shares the 16-bit buffers `StemTracks::pcm` hands to an
/// export (no second copy), and with every other reference gone, seeks that carry the mix
/// from chain to chain free nothing on the DSP thread (the old chains go to the trash).
#[test]
fn the_played_mix_shares_the_stems_and_never_frees_them_on_the_dsp_thread() {
    let stems = sine_stems(&[220.0, 440.0, 660.0], 1.0, 0.2);
    let pcm = pcm_of(&stems[0]);
    let t = tracks(&stems);
    let mix = t.take().unwrap();
    assert!(mix.shares(t.pcm()), "the played mix copied the stems");
    let export = t.pcm().clone();
    assert!(mix.shares(&export));
    drop((t, export)); // the chain's mix now holds the last references
    let p = params(100.0);
    let mut pipes = Pipes::new(&p);
    let st = worker::build(key(Quality::Best)).unwrap();
    pipes.seek(rt::live_with(&pcm, Some(Input::Stems(mix)), 0.0, st, &p, 1));
    pipes.shared.playing.store(true, Ordering::Release);
    for _ in 0..4 {
        pipes.callback();
    }
    for g in 2..4 {
        let st = worker::build(key(Quality::Best)).unwrap();
        let next = rt::live_with(&pcm, Some(Input::Carry), 0.2 * f64::from(g), st, &p, g);
        assert_no_alloc(|| {
            pipes.seek(next);
            for _ in 0..4 {
                pipes.callback();
            }
        });
    }
    let live = pipes.p.dsp.live_mut().unwrap();
    assert_eq!(live.generation, 3);
    assert!(live.chain.source_mut().stems_mut().is_some());
}

/// AC5 live: the neutral mix of 3 stems plays the song, within the stems' 16-bit rounding
/// (at most N·½ LSB per sample; the fake split puts each frame in one stem).
#[test]
fn neutral_stems_play_the_song() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let pcm = pcm_of(&signal::stereo_pattern(SR, 2.0));
    let stems = tracks(&fake(&pcm, 3));
    let p = params(100.0);
    let song = live_with(&pcm, &p, None, |_| {}, |_, _| false);
    let mixed = live_with(
        &pcm,
        &p,
        None,
        |pb| {
            pb.set_stems(Some(&stems));
            pb.set_stem_mix(&[StemLevel::default(); 3]);
        },
        |_, _| false,
    );
    for ch in 0..2 {
        let (s, m) = (
            signal::channel(&song, 2, ch),
            signal::channel(&mixed, 2, ch),
        );
        let t = null_test(&s, &m, SR as usize).unwrap();
        let first = |x: &[f32]| x.iter().position(|v| v.abs() > 1e-6);
        eprintln!(
            "neutral ch{ch}: lag {} residual {:.1} dBFS; first sound song {:?} mixed {:?}; len {} {}",
            t.lag,
            t.residual_dbfs,
            first(&s),
            first(&m),
            s.len(),
            m.len()
        );
        assert_eq!(t.lag, 0);
        assert!(
            t.residual_dbfs <= -90.0,
            "ch{ch}: {:.1} dBFS",
            t.residual_dbfs
        );
    }
}

/// AC6: export of a stem mix (`render::mix_stems` over the tracks' shared 16-bit stems, then
/// `render`) equals live playback with the same mix, as `SPEC-EXP-001` AC1 (−60 dBFS), for 3
/// and 5 stems.
#[test]
fn export_with_a_stem_mix_equals_live_playback() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let pcm = pcm_of(&signal::stereo_pattern(SR, 2.0));
    let cases: [(&str, f64, Vec<StemLevel>); 2] = [
        (
            "3 stems, solo 100%",
            100.0,
            vec![
                level(3.0, false, true),
                level(0.0, false, false),
                level(0.0, true, true),
            ],
        ),
        (
            "5 stems 70%",
            70.0,
            vec![
                level(-6.0, false, false),
                level(0.0, true, false),
                level(3.0, false, false),
                level(0.0, false, false),
                level(f32::NEG_INFINITY, false, false),
            ],
        ),
    ];
    let (mut report, mut failures) = (Vec::new(), Vec::new());
    for (name, pct, levels) in cases {
        // One copy of the stems: the tracks the engine plays, shared with the export.
        let t = tracks(&fake(&pcm, levels.len()));
        let mixed = mix_stems(t.pcm(), &levels).unwrap();
        let speed = Speed::from_percent(pct).value;
        let settings = Settings {
            speed,
            ..Settings::default()
        };
        let mut rendered = render(&mixed, &settings, &AtomicBool::new(false), &mut |_| {})
            .unwrap()
            .samples;
        play_fade_in(&mut rendered);
        let p = Params {
            speed,
            ..Params::default()
        };
        let setup = |pb: &mut super::AudioPlayback<_>| {
            pb.set_stems(Some(&t));
            pb.set_stem_mix(&levels);
        };
        let captured = live_with(&pcm, &p, None, setup, |_, _| false);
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

/// M7-03 (ADR 0011 §1): nested stems. `vocals` (fake stem 1 of 2) is split again into 3
/// children (fake nested mode); with the children loaded the parent is not summed, so the
/// neutral mix is the song (no double vocals), and muting the parent mutes its children. Live
/// playback and the export apply the rule identically.
#[test]
fn nested_stems_play_and_export_the_same_without_the_parent() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let pcm = pcm_of(&signal::stereo_pattern(SR, 2.0));
    let top = fake(&pcm, 2);
    let children = FakeSeparator::nested(3)
        .separate(&pcm_of(&top[0]), &|_| {}, &AtomicBool::new(false))
        .unwrap();
    let names: Vec<String> = ["vocals", "other"]
        .into_iter()
        .map(String::from)
        .chain(children.iter().map(|c| format!("vocals/{}", c.name)))
        .collect();
    assert_eq!(
        names[2..],
        ["vocals/child1", "vocals/child2", "vocals/child3"]
    );
    let mut all = top.clone();
    all.extend(children.into_vec().into_iter().map(|c| c.pcm.samples));
    let t = tracks(&all).nested(&names).unwrap();
    let neutral = vec![StemLevel::default(); 5];
    let song16 = mix_stems(tracks(&top).pcm(), &neutral[..2]).unwrap();
    let nested = mix_stems(t.pcm(), &neutral).unwrap();
    let diff = song16
        .to_interleaved()
        .iter()
        .zip(nested.to_interleaved())
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(diff <= 4.0 / 32768.0, "no double vocals: max diff {diff}");
    let mut muted = neutral.clone();
    muted[0].mute = true;
    let (mut report, mut failures) = (Vec::new(), Vec::new());
    for (name, levels) in [("nested neutral", &neutral), ("parent muted", &muted)] {
        let mixed = mix_stems(t.pcm(), levels).unwrap();
        let mut rendered = render(
            &mixed,
            &Settings::default(),
            &AtomicBool::new(false),
            &mut |_| {},
        )
        .unwrap()
        .samples;
        play_fade_in(&mut rendered);
        let setup = |pb: &mut super::AudioPlayback<_>| {
            // Fresh tracks per run: a load takes the tracks' mix.
            pb.set_stems(Some(&tracks(&all).nested(&names).unwrap()));
            pb.set_stem_mix(levels);
        };
        let captured = live_with(&pcm, &Params::default(), None, setup, |_, _| false);
        compare(
            name,
            &rendered,
            &captured,
            (-60.0, 0.1),
            &mut report,
            &mut failures,
        );
        if name == "parent muted" {
            // Only `other` plays: the children of the muted parent are silent too.
            let other = mix_stems(tracks(&top[1..]).pcm(), &neutral[..1]).unwrap();
            let d = other
                .to_interleaved()
                .iter()
                .zip(mixed.to_interleaved())
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            assert!(d <= 1e-6, "muted parent: max diff {d}");
        }
    }
    eprintln!("{}", report.join("\n"));
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// AC4 live: mute, gain, solo and back to neutral glide with no click; a seek with stems
/// on carries the mix (it keeps playing); unloading them plays the song (here silence).
#[test]
fn stem_changes_glide_and_the_source_switches() {
    let _serial = SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let secs = 3.0;
    let pcm = pcm_of(&vec![0.0; (secs * f64::from(SR)) as usize * 2]);
    let stems = tracks(&sine_stems(&[220.0, 440.0, 660.0], secs, 0.2));
    let neutral = [StemLevel::default(); 3];
    let captured = live_with(
        &pcm,
        &params(100.0),
        None,
        |pb| {
            pb.set_stems(Some(&stems));
            pb.set_stem_mix(&neutral);
        },
        |pb, step| {
            let n = StemLevel::default();
            match step {
                30 => pb.set_stem_mix(&[n, level(0.0, true, false), n]),
                60 => pb.set_stem_mix(&[level(-12.0, false, false), level(0.0, true, false), n]),
                90 => pb.set_stem_mix(&[n, n, level(0.0, false, true)]),
                120 => pb.set_stem_mix(&neutral),
                150 => pb.seek(Time::from_secs(1.0)),
                200 => pb.set_stems(None),
                _ => return false,
            }
            true
        },
    );
    let left = signal::channel(&captured, 2, 0);
    let sr = f64::from(SR);
    assert_no_clicks(&left[(0.1 * sr) as usize..(1.45 * sr) as usize], SR);
    let solo = rms(&captured, 1.0, 1.15);
    assert!(
        (solo - 0.2 / 2f64.sqrt()).abs() < 0.01,
        "only the soloed stem: {solo}"
    );
    assert!(rms(&captured, 1.7, 1.95) > 0.2, "all stems after the seek");
    assert!(rms(&captured, 2.2, 2.5) < 1e-4, "the song after unloading");
}
