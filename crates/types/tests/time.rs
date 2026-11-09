// SPDX-License-Identifier: GPL-3.0-or-later
//! The shared time syntax (spec README): every example, plus parse ∘ format = id.
#![allow(clippy::unwrap_used)] // Tests panic on purpose when a value fails to parse.

use proptest::prelude::*;
use slowdown_types::{Time, TimeContext, TimeRef};

struct Song(f64);
impl TimeContext for Song {
    fn duration(&self) -> Time {
        Time::from_secs(self.0)
    }
    fn named(&self, name: &str) -> Option<Time> {
        match name {
            "verse" => Some(Time::from_secs(10.0)),
            "verse-2" => Some(Time::from_secs(99.0)),
            _ => None,
        }
    }
    fn marker(&self, number: usize) -> Option<Time> {
        let secs = [5.0, 20.0, 30.0];
        secs.get(number.checked_sub(1)?)
            .map(|&s| Time::from_secs(s))
    }
}

const SONG: Song = Song(4000.0);

fn resolve(s: &str) -> f64 {
    let r = TimeRef::parse(s).unwrap_or_else(|e| panic!("{s}: {e}"));
    let t = r.resolve(&SONG).unwrap_or_else(|e| panic!("{s}: {e}"));
    assert!(t.warning.is_none(), "{s}");
    t.value.secs()
}

/// README "Time syntax": every example.
#[test]
fn spec_readme_time_syntax_examples() {
    assert_eq!(resolve("83.5"), 83.5);
    assert_eq!(resolve("1:23.450"), 83.45);
    assert_eq!(resolve("1:02:03.250"), 3723.25);
    assert_eq!(resolve("1:05"), 65.0);
    assert_eq!(resolve("start"), 0.0);
    assert_eq!(resolve("end"), 4000.0);
    assert_eq!(resolve("@verse"), 10.0);
    assert_eq!(resolve("@verse+2.0"), 12.0);
    assert_eq!(resolve("@verse-0.5"), 9.5);
    assert_eq!(resolve("@3"), 30.0);
    assert_eq!(resolve("@1+1"), 6.0);
    // An exact name wins over an offset; otherwise the last offset is split off.
    assert_eq!(resolve("@verse-2"), 99.0);
    assert_eq!(resolve("@verse-3"), 7.0);
    for bad in [
        "", "@", "@+2", "1:60", "1:5:00", "1:00:60", "a:00", "1::2", "@0", "x",
    ] {
        assert!(TimeRef::parse(bad).is_err(), "{bad:?} should not parse");
    }
    assert!(TimeRef::parse("@chorus").unwrap().resolve(&SONG).is_err());
    assert!(TimeRef::parse("@4").unwrap().resolve(&SONG).is_err());
}

/// README: a time outside `[0, duration]` is clamped and a warning is reported.
#[test]
fn spec_readme_time_clamped_with_warning() {
    for (input, secs) in [
        ("4500", 4000.0),
        ("-3", 0.0),
        ("@1-10", 0.0),
        ("end+1", 4000.0),
    ] {
        let t = TimeRef::parse(input).unwrap().resolve(&SONG).unwrap();
        assert_eq!(t.value.secs(), secs, "{input}");
        assert!(t.warning.is_some(), "{input}");
    }
}

/// README display format: `m:ss.fff`, or `h:mm:ss.fff` from one hour.
#[test]
fn spec_readme_time_display() {
    assert_eq!(Time::from_secs(83.45).to_string(), "1:23.450");
    assert_eq!(Time::from_secs(3723.25).to_string(), "1:02:03.250");
    assert_eq!(Time::from_secs(0.0).to_string(), "0:00.000");
    assert_eq!(Time::from_secs(59.9996).to_string(), "1:00.000");
}

/// Sample positions convert to and from source time.
#[test]
fn sample_pos_conversion() {
    let t = Time::from_secs(1.5);
    assert_eq!(t.to_sample_pos(48_000).0, 72_000);
    assert_eq!(t.to_sample_pos(48_000).to_time(48_000), t);
    assert_eq!(Time::from_secs(-1.0).to_sample_pos(44_100).0, 0);
}

proptest! {
    /// README time syntax: displayed times (ms resolution) parse back exactly.
    #[test]
    fn time_roundtrip(ms in 0u64..400_000_000) {
        let t = Time::from_secs(ms as f64 / 1000.0);
        let back = TimeRef::parse(&t.to_string()).unwrap().resolve(&Song(1e9)).unwrap().value;
        prop_assert!((back.secs() - t.secs()).abs() < 1e-9, "{} vs {}", back.secs(), t.secs());
    }
}
