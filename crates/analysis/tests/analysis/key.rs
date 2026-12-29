// SPDX-License-Identifier: GPL-3.0-or-later
//! Key detection on synthesized I-IV-V-I chord sequences.

use crate::signals::{chords, run};
use lento_analysis::{Key, Mode};

fn key_of(seq: &[&[u8]], rate: u32, cents: f64) -> Key {
    // Four rounds of I-IV-V-I, one second per chord.
    let rounds: Vec<&[u8]> = seq.iter().copied().cycle().take(seq.len() * 4).collect();
    let a = run(&chords(&rounds, 1.0, rate, cents), 1, rate);
    let k = a.key.expect("key found");
    eprintln!(
        "key {} at {rate} Hz, {cents} cents: confidence {:.2}",
        k.name(),
        k.confidence
    );
    k
}

pub(super) const C_MAJOR: [&[u8]; 4] = [
    &[48, 60, 64, 67],
    &[53, 60, 65, 69],
    &[43, 59, 62, 67],
    &[48, 60, 64, 67],
];
pub(super) const A_MINOR: [&[u8]; 4] = [
    &[45, 60, 64, 69],
    &[50, 62, 65, 69],
    &[40, 59, 64, 68],
    &[45, 60, 64, 69],
];
const FS_MAJOR: [&[u8]; 4] = [
    &[42, 61, 66, 70],
    &[47, 63, 66, 71],
    &[49, 61, 65, 68],
    &[42, 61, 66, 70],
];

#[test]
fn c_major_cadence_is_c_major() {
    let k = key_of(&C_MAJOR, 44_100, 0.0);
    assert_eq!((k.tonic, k.mode), (0, Mode::Major), "{}", k.name());
}

#[test]
fn a_minor_cadence_is_a_minor() {
    let k = key_of(&A_MINOR, 44_100, 0.0);
    assert_eq!((k.tonic, k.mode), (9, Mode::Minor), "{}", k.name());
}

#[test]
fn f_sharp_major_cadence_is_f_sharp_major() {
    let k = key_of(&FS_MAJOR, 44_100, 0.0);
    assert_eq!((k.tonic, k.mode), (6, Mode::Major), "{}", k.name());
    assert_eq!(k.name(), "F# major");
}

#[test]
fn detuned_by_30_cents_still_finds_the_key() {
    let k = key_of(&C_MAJOR, 44_100, 30.0);
    assert_eq!((k.tonic, k.mode), (0, Mode::Major), "{}", k.name());
    let k = key_of(&A_MINOR, 44_100, -30.0);
    assert_eq!((k.tonic, k.mode), (9, Mode::Minor), "{}", k.name());
}

#[test]
fn key_is_the_same_at_48_khz() {
    let k = key_of(&A_MINOR, 48_000, 0.0);
    assert_eq!((k.tonic, k.mode), (9, Mode::Minor), "{}", k.name());
    let k = key_of(&FS_MAJOR, 48_000, 0.0);
    assert_eq!((k.tonic, k.mode), (6, Mode::Major), "{}", k.name());
}
