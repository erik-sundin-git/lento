// SPDX-License-Identifier: GPL-3.0-or-later
//! Tempo, beats and downbeat on click tracks.

use crate::signals::{beat_times, click_track, f_measure, run, swing_track};

const RATE: u32 = 44_100;

fn check_clicks(bpm: f64) {
    let a = run(&click_track(bpm, 30.0, RATE, 2, None), 2, RATE);
    let t = a.tempo.expect("tempo found");
    let err = (t.bpm - bpm).abs() / bpm;
    let f = f_measure(&a.beats, &beat_times(bpm, 0.37, 30.0), 0.07);
    eprintln!(
        "{bpm} BPM: got {:.3} (err {:.3} %), F {f:.3}, conf {:.2}, first {:.3}",
        t.bpm,
        err * 100.0,
        t.confidence,
        t.first_beat_s
    );
    assert!(err < 0.01, "{bpm} BPM: got {}", t.bpm);
    assert!(f >= 0.9, "{bpm} BPM: beat F {f}");
    assert!(
        t.confidence > 0.5,
        "clear clicks are confident: {}",
        t.confidence
    );
}

#[test]
fn click_track_70_bpm_tempo_and_beats() {
    check_clicks(70.0);
}

#[test]
fn click_track_100_bpm_tempo_and_beats() {
    check_clicks(100.0);
}

#[test]
fn click_track_128_bpm_tempo_and_beats() {
    check_clicks(128.0);
}

#[test]
fn click_track_174_bpm_tempo_and_beats() {
    check_clicks(174.0);
}

#[test]
fn clear_material_has_no_octave_error() {
    for bpm in [64.0, 90.0, 140.0, 190.0] {
        let a = run(&click_track(bpm, 20.0, RATE, 1, None), 1, RATE);
        let got = a.tempo.expect("tempo").bpm;
        assert!((got / bpm - 1.0).abs() < 0.02, "{bpm} BPM gave {got}");
    }
}

#[test]
fn accented_downbeat_every_four_beats_is_found() {
    let bpm = 110.0;
    let a = run(&click_track(bpm, 30.0, RATE, 1, Some(4)), 1, RATE);
    assert_eq!(a.beats_per_bar, 4);
    let d = a.downbeat_s.expect("downbeat");
    let bar = 4.0 * 60.0 / bpm;
    // Any accented click (0.37 + k * bar) is a right answer.
    let off = ((d - 0.37) / bar).fract().abs();
    let off = off.min(1.0 - off) * bar;
    assert!(off < 0.07, "downbeat {d} is {off} s off a bar line");
}

#[test]
fn accent_every_three_beats_gives_three_four() {
    let bpm = 120.0;
    let a = run(&click_track(bpm, 30.0, RATE, 1, Some(3)), 1, RATE);
    assert_eq!(a.beats_per_bar, 3);
    let d = a.downbeat_s.expect("downbeat");
    let bar = 3.0 * 60.0 / bpm;
    let off = ((d - 0.37) / bar).fract().abs();
    assert!(off.min(1.0 - off) * bar < 0.07, "downbeat {d}");
}

#[test]
fn swing_click_keeps_the_beat_tempo() {
    let bpm = 120.0;
    let a = run(&swing_track(bpm, 30.0, RATE), 1, RATE);
    let got = a.tempo.expect("tempo").bpm;
    let f = f_measure(&a.beats, &beat_times(bpm, 0.37, 30.0), 0.07);
    eprintln!("swing: {got:.3} BPM, F {f:.3}");
    assert!((got / bpm - 1.0).abs() < 0.04, "swing gave {got}");
}

#[test]
fn rates_44100_and_48000_agree() {
    let bpm = 100.0;
    let a = run(&click_track(bpm, 20.0, 44_100, 1, Some(4)), 1, 44_100);
    let b = run(&click_track(bpm, 20.0, 48_000, 1, Some(4)), 1, 48_000);
    let (ta, tb) = (a.tempo.unwrap(), b.tempo.unwrap());
    assert!(
        (ta.bpm - tb.bpm).abs() / bpm < 0.005,
        "{} vs {}",
        ta.bpm,
        tb.bpm
    );
    assert!((ta.first_beat_s - tb.first_beat_s).abs() < 0.02);
    assert_eq!(a.beats.len(), b.beats.len());
    assert!((a.downbeat_s.unwrap() - b.downbeat_s.unwrap()).abs() < 0.02);
}
