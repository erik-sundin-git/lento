// SPDX-License-Identifier: GPL-3.0-or-later
//! Pitch parsing: every spec example, plus parse ∘ format = id.
#![allow(clippy::unwrap_used)] // Tests panic on purpose when a value fails to parse.

use proptest::prelude::*;
use slowdown_types::Pitch;

/// SPEC-PLAY-030 AC4, SPEC-CLI-004: pitch syntax and normalisation.
#[test]
fn spec_play_030_ac4_pitch_examples() {
    for (input, st, c) in [
        ("-2st+15c", -2, 15),
        ("-1.85", -2, 15),
        ("+50c", 0, 50),
        ("-2", -2, 0),
        ("+3st", 3, 0),
        ("-35c", 0, -35),
        ("0", 0, 0),
        ("+0.5", 0, 50),   // 50 c: half rounds toward zero
        ("-1.5", -1, -50), // -150 c
        ("1.51", 2, -49),
        ("+80c", 1, -20),
        ("15c-2st", -2, 15),
        ("\u{2212}2 st +15 c", -2, 15), // display form
        ("0 st +50 c", 0, 50),
        ("+3 st 0 c", 3, 0),
    ] {
        let got = Pitch::parse(input).unwrap_or_else(|e| panic!("{input}: {e}"));
        assert!(got.warning.is_none(), "{input}");
        let p = got.value;
        assert_eq!((p.semitones(), p.cents()), (st, c), "{input}");
    }
    for bad in [
        "", "st", "c", "+", "2st3st", "1c2c", "2x", "1..5", "2 3", "nan",
    ] {
        assert!(Pitch::parse(bad).is_err(), "{bad:?} should not parse");
    }
}

/// SPEC-PLAY-030 AC4: totals beyond ±1250 cents are clamped (with a warning).
#[test]
fn spec_play_030_ac4_pitch_clamped() {
    let p = Pitch::parse("+13st").unwrap();
    assert_eq!(p.value.total_cents(), 1250);
    assert_eq!((p.value.semitones(), p.value.cents()), (12, 50));
    assert!(p.warning.is_some());
    let n = Pitch::parse("-12st-60c").unwrap();
    assert_eq!(n.value.total_cents(), -1250);
    assert!(n.warning.is_some());
    assert!(Pitch::parse("+12st+50c").unwrap().warning.is_none());
    assert_eq!(Pitch::from_parts(-2, 15).value.total_cents(), -185);
}

/// README display format `−2 st +15 c`; the alternate form is the CLI form.
#[test]
fn pitch_display() {
    let p = Pitch::from_cents(-185).value;
    assert_eq!(p.to_string(), "\u{2212}2 st +15 c");
    assert_eq!(format!("{p:#}"), "-2st+15c");
    assert_eq!(Pitch::ZERO.to_string(), "0 st 0 c");
    assert!((Pitch::from_cents(1200).value.ratio() - 2.0).abs() < 1e-12);
}

proptest! {
    /// SPEC-PLAY-030 AC1/AC4: both display forms round-trip for every total.
    #[test]
    fn pitch_roundtrip(cents in -1250i32..=1250) {
        let p = Pitch::from_cents(cents).value;
        prop_assert_eq!(Pitch::parse(&p.to_string()).unwrap().value, p);
        prop_assert_eq!(Pitch::parse(&format!("{p:#}")).unwrap().value, p);
        prop_assert!(p.cents().abs() <= 50 && p.semitones().abs() <= 12);
        prop_assert_eq!(100 * p.semitones() + p.cents(), cents);
    }
}
