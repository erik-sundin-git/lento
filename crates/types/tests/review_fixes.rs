// SPDX-License-Identifier: GPL-3.0-or-later
//! Regression tests for the M1-01 review (fix round 1), plus fuzzing of every
//! parser with near-miss and arbitrary strings.
#![allow(clippy::unwrap_used)] // Tests panic on purpose when a value fails to parse.

use proptest::prelude::*;
use slowdown_types::{
    Pitch, Quality, Speed, StretchEngineKind, Time, TimeContext, TimeRef, validate_name,
};

struct Song;
impl TimeContext for Song {
    fn duration(&self) -> Time {
        Time::from_secs(300.0)
    }
    fn named(&self, name: &str) -> Option<Time> {
        match name {
            "verse" => Some(Time::from_secs(10.0)),
            "a-b" => Some(Time::from_secs(40.0)),
            "take 2" => Some(Time::from_secs(50.0)),
            _ => None,
        }
    }
    fn marker(&self, number: usize) -> Option<Time> {
        (number == 2).then(|| Time::from_secs(20.0))
    }
}

fn at(s: &str) -> f64 {
    let r = TimeRef::parse(s).unwrap_or_else(|e| panic!("{s}: {e}"));
    r.resolve(&Song)
        .unwrap_or_else(|e| panic!("{s}: {e}"))
        .value
        .secs()
}

/// Review 2: ratio and percent forms round ties the same way (integer math).
#[test]
fn speed_ratio_and_percent_ties_agree() {
    assert_eq!(Speed::parse("0.2035x").unwrap().value.percent(), 20.4);
    assert_eq!(Speed::parse("20.35%").unwrap().value.percent(), 20.4);
    assert_eq!(Speed::parse("0.70049").unwrap().value.percent(), 70.0);
    let w = Speed::parse("300%").unwrap().warning.unwrap();
    assert_eq!(w.requested, "300%");
}

/// Review 3 and 4: exact names win, then the last offset is split off; spaces are trimmed.
#[test]
fn name_offsets_and_whitespace() {
    assert_eq!(at("@a-b"), 40.0); // exact match, not "a" minus b
    assert_eq!(at("@a-b-1"), 39.0); // last split
    assert_eq!(at("@ verse +2 "), 12.0);
    assert_eq!(at("@take 2"), 50.0);
    assert_eq!(at("@take 2 + 1.5"), 51.5);
    assert_eq!(at("@2 - 1"), 19.0);
    assert_eq!(at("start + 2"), 2.0);
    assert_eq!(at("end -2"), 298.0);
    assert_eq!(at("end - 2"), 298.0);
    assert_eq!(at("END-2"), 298.0);
    assert!(TimeRef::parse("@ +2").is_err());
    assert!(TimeRef::parse("@x").unwrap().resolve(&Song).is_err());
}

/// Review 3: names that `@name` could not find are rejected up front.
#[test]
fn validate_name_rejects_ambiguous_names() {
    for ok in ["verse", "a-b", "take 2", "solo+", "x-1a"] {
        assert!(validate_name(ok).is_ok(), "{ok}");
    }
    for bad in ["", " ", " verse", "3", "verse-2", "solo+0.5", "a - 1"] {
        assert!(validate_name(bad).is_err(), "{bad:?}");
    }
}

/// Review 8: fractional cents round half toward zero; strict grammar; warning text.
#[test]
fn pitch_rounding_strictness_and_warning() {
    assert_eq!(Pitch::parse("15.5c").unwrap().value.total_cents(), 15);
    assert_eq!(Pitch::parse("-15.5c").unwrap().value.total_cents(), -15);
    assert_eq!(Pitch::parse("15.51c").unwrap().value.total_cents(), 16);
    assert_eq!(Pitch::parse("1.855").unwrap().value.total_cents(), 185);
    for bad in ["3c3", "-2-15c", "3 3c", "2st-1"] {
        assert!(Pitch::parse(bad).is_err(), "{bad:?}");
    }
    let huge = "+99999999999999999999st";
    let w = Pitch::parse(huge).unwrap().warning.unwrap();
    assert_eq!(w.requested, huge);
}

/// Review 9: half-sample ties on whole milliseconds are exact (round up).
#[test]
fn sample_pos_exact_on_ties() {
    assert_eq!(Time::from_secs(0.005).to_sample_pos(44_100).0, 221); // 220.5
    assert_eq!(Time::from_secs(1.015).to_sample_pos(44_100).0, 44_762); // 44761.5
    assert_eq!(Time::from_secs(f64::NAN).to_sample_pos(48_000).0, 0);
}

/// Review 10: long songs show hours throughout; NaN shows `--:--`.
#[test]
fn display_with_duration_and_nan() {
    let hour = Time::from_secs(3600.0);
    assert_eq!(
        Time::from_secs(83.45)
            .display_with_duration(hour)
            .to_string(),
        "0:01:23.450"
    );
    let short = Time::from_secs(200.0);
    assert_eq!(
        Time::from_secs(83.45)
            .display_with_duration(short)
            .to_string(),
        "1:23.450"
    );
    assert_eq!(Time::from_secs(f64::NAN).to_string(), "--:--");
}

/// Quality: spec names, and the engine mapping lives in one function.
#[test]
fn quality_engine_mapping() {
    assert_eq!(Quality::Best.engine(), StretchEngineKind::R3Finer);
    assert_eq!(Quality::Balanced.engine(), StretchEngineKind::R2Mixed);
    assert_eq!(Quality::Fast.engine(), StretchEngineKind::R3Short);
}

proptest! {
    /// Review 2: `N%` and the same value as a ratio `Nx` (N / 100) always agree.
    #[test]
    fn speed_percent_and_ratio_forms_agree(n in 0u32..400_000) {
        let percent = format!("{}.{:03}%", n / 1000, n % 1000);
        let ratio = format!("{}.{:05}x", n / 100_000, n % 100_000);
        let (p, r) = (Speed::parse(&percent).unwrap(), Speed::parse(&ratio).unwrap());
        prop_assert_eq!(p.value, r.value);
        prop_assert_eq!(p.warning.is_some(), r.warning.is_some());
    }

    /// Review 9: whole milliseconds convert exactly, like integer math.
    #[test]
    fn sample_pos_matches_integer_math(ms in 1u64..10_000_000, rate in prop::sample::select(vec![8_000u32, 22_050, 44_100, 48_000, 96_000])) {
        let t = Time::from_secs(ms as f64 / 1000.0);
        prop_assert_eq!(t.to_sample_pos(rate).0, (ms * u64::from(rate) + 500) / 1000);
    }

    /// No parser panics on near-miss input; a success is always in range.
    #[test]
    fn near_miss_inputs_never_panic(s in "[ @+\\-−.:0-9stcx%]{0,12}(verse|start|end)?[ +\\-.0-9]{0,6}") {
        if let Ok(c) = Speed::parse(&s) {
            prop_assert!((20.0..=200.0).contains(&c.value.percent()));
        }
        if let Ok(c) = Pitch::parse(&s) {
            prop_assert!(c.value.total_cents().abs() <= 1250);
        }
        if let Ok(r) = TimeRef::parse(&s) {
            if let Ok(t) = r.resolve(&Song) {
                prop_assert!((0.0..=300.0).contains(&t.value.secs()));
            }
        }
    }

    /// No parser panics on arbitrary text.
    #[test]
    fn arbitrary_inputs_never_panic(s in "\\PC{0,40}") {
        let _ = Speed::parse(&s);
        let _ = Pitch::parse(&s);
        let _ = s.parse::<Quality>();
        let _ = validate_name(&s);
        if let Ok(r) = TimeRef::parse(&s) {
            let _ = r.resolve(&Song);
        }
    }
}
