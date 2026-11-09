// SPDX-License-Identifier: GPL-3.0-or-later
//! Speed and quality parsing: every spec example, plus parse ∘ format = id.
#![allow(clippy::unwrap_used)] // Tests panic on purpose when a value fails to parse.

use proptest::prelude::*;
use slowdown_types::{Quality, Speed};

/// SPEC-PLAY-020 AC4, SPEC-CLI-004: typed speed entry.
#[test]
fn spec_play_020_ac4_speed_examples() {
    for (input, percent) in [
        ("75", 75.0),
        ("75%", 75.0),
        ("0.75", 75.0),
        ("0.75x", 75.0),
        ("70%", 70.0),
        ("0.7", 70.0),
        ("4.9", 200.0), // ratio 4.9, clamped
        ("5", 20.0),    // not below 5, so a percentage, clamped
        ("1", 100.0),
        (" 120.5 % ", 120.5),
        ("1.5X", 150.0),
        ("75.0%", 75.0),
        ("33.33%", 33.3), // 0.1% resolution
    ] {
        let got = Speed::parse(input).unwrap_or_else(|e| panic!("{input}: {e}"));
        assert_eq!(got.value.percent(), percent, "{input}");
    }
    for bad in ["", "%", "x", "abc", "75%%", "nan", "inf", "0.75xx", "1e400"] {
        assert!(Speed::parse(bad).is_err(), "{bad:?} should not parse");
    }
}

/// SPEC-PLAY-020 AC1, SPEC-CLI-003 AC2: out-of-range speed is clamped with a warning.
#[test]
fn spec_play_020_ac1_speed_clamped_with_warning() {
    let high = Speed::parse("300%").unwrap();
    assert_eq!(high.value, Speed::MAX);
    assert!(high.warning.unwrap().to_string().contains("200.0%"));
    let low = Speed::parse("0.1x").unwrap();
    assert_eq!(low.value, Speed::MIN);
    assert!(low.warning.is_some());
    assert!(Speed::parse("-50%").unwrap().warning.is_some());
    for ok in ["20%", "200%", "100%"] {
        assert!(Speed::parse(ok).unwrap().warning.is_none(), "{ok}");
    }
    assert_eq!(Speed::from_ratio(0.7).value.ratio(), 0.7);
    assert_eq!(Speed::NORMAL.ratio(), 1.0);
}

/// README display format: one decimal.
#[test]
fn speed_display() {
    assert_eq!(Speed::parse("75").unwrap().value.to_string(), "75.0%");
    assert_eq!(Speed::MIN.to_string(), "20.0%");
}

/// SPEC-PLAY-040: quality mode names.
#[test]
fn spec_play_040_quality_names() {
    assert_eq!(Quality::default(), Quality::Finer);
    for (s, q) in [
        ("best", Quality::Finer),
        ("balanced", Quality::R2Mixed),
        ("fast", Quality::Short),
    ] {
        assert_eq!(s.parse::<Quality>().unwrap(), q);
        assert_eq!(q.to_string(), s);
    }
    assert!("finer".parse::<Quality>().is_err());
}

proptest! {
    /// SPEC-PLAY-020 AC1: every 0.1% step round-trips through its display form.
    #[test]
    fn speed_roundtrip(tenths in 200u16..=2000) {
        let s = Speed::from_percent(f64::from(tenths) / 10.0).value;
        let back = Speed::parse(&s.to_string()).unwrap();
        prop_assert_eq!(back.value, s);
        prop_assert!(back.warning.is_none());
    }
}
