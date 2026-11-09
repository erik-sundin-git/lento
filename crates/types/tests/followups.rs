// SPDX-License-Identifier: GPL-3.0-or-later
//! M1-01e review follow-ups: exact `Speed::from_tenths`, normalised `@name` references,
//! and near-miss inputs whose accept/reject and clamp-warning outcome is known.
#![allow(clippy::unwrap_used)] // Tests panic on purpose when a value fails to parse.

use proptest::prelude::*;
use slowdown_types::{Pitch, Speed, Time, TimeContext, TimeRef};

struct Song;
impl TimeContext for Song {
    fn duration(&self) -> Time {
        Time::from_secs(300.0)
    }
    fn named(&self, name: &str) -> Option<Time> {
        (name == "verse").then(|| Time::from_secs(10.0))
    }
    fn marker(&self, _: usize) -> Option<Time> {
        None
    }
}

/// `from_tenths` is exact and clamps with a warning, like `parse`.
#[test]
fn speed_from_tenths() {
    assert_eq!(Speed::from_tenths(755).value.percent(), 75.5);
    assert_eq!(Speed::from_tenths(755).value.tenths(), 755);
    assert!(Speed::from_tenths(200).warning.is_none());
    let low = Speed::from_tenths(-5);
    assert_eq!(low.value, Speed::MIN);
    assert_eq!(low.warning.unwrap().requested, "-0.5%");
    assert_eq!(Speed::from_tenths(i32::MAX).value, Speed::MAX);
}

/// `@verse+2` and `@verse +2` are the same reference, and the accessor splits it.
#[test]
fn name_normal_form_and_accessor() {
    let p = |s| TimeRef::parse(s).unwrap();
    for same in ["@verse +2", "@ verse + 2 ", "@verse+2.0", "@verse+02"] {
        assert_eq!(p(same), p("@verse+2"), "{same}");
    }
    assert_eq!(p("@verse - 0.5").name_offset(), Some(("verse", -0.5)));
    assert_eq!(p("@take 2").name_offset(), Some(("take 2", 0.0)));
    assert_eq!(p("@a-b").name_offset(), Some(("a-b", 0.0)));
    assert_eq!(p("@3").name_offset(), None);
    assert_eq!(p("@verse-0"), p("@verse+0"));
    assert_eq!(p("@verse - 0.0"), p("@verse"));
    assert!(p("@verse-0").name_offset().unwrap().1.is_sign_positive());
    assert_eq!(p("@2-0"), p("@2+0"));
    assert_eq!(p("@verse +2").resolve(&Song).unwrap().value.secs(), 12.0);
}

/// A sign with no offset after it is an error, not part of the name.
#[test]
fn dangling_sign_is_an_error() {
    for bad in ["@+", "@-", "@verse+", "@verse -", "@a+-2", "@3+", "@ + "] {
        assert!(TimeRef::parse(bad).is_err(), "{bad:?}");
    }
}

fn tenths_text(t: i32) -> String {
    let sign = if t < 0 { "-" } else { "" };
    format!("{sign}{}.{}", t.unsigned_abs() / 10, t.unsigned_abs() % 10)
}

proptest! {
    /// Speed: a well-formed percentage is accepted, warns exactly when out of range,
    /// and one stray character makes it a parse error.
    #[test]
    fn speed_near_misses(t in -5000i32..30_000, junk in prop::sample::select(vec!["%%", "x%", "%x", ".5%", "%5", "x"])) {
        let text = tenths_text(t);
        let got = Speed::parse(&format!("{text}%")).unwrap();
        prop_assert_eq!(got.value, Speed::from_tenths(t).value);
        prop_assert_eq!(got.warning.is_some(), !(200..=2000).contains(&t));
        let mangled = format!("{text}{junk}");
        prop_assert_eq!(Speed::parse(&mangled).is_err(), junk != "x", "{}", mangled);
    }

    /// Pitch: `±Nst±Mc` is accepted and warns exactly beyond ±1250 cents; a repeated
    /// unit or a bare number next to a unit is a parse error.
    #[test]
    fn pitch_near_misses(st in -30i32..30, c in -99i32..99) {
        let got = Pitch::parse(&format!("{st:+}st{c:+}c")).unwrap();
        let total = st * 100 + c;
        prop_assert_eq!(got.value.total_cents(), total.clamp(-1250, 1250));
        prop_assert_eq!(got.warning.is_some(), total.abs() > 1250);
        for bad in [format!("{st:+}st{c:+}c{c:+}c"), format!("{st:+}st{st:+}st"), format!("{st:+}{c:+}c")] {
            prop_assert!(Pitch::parse(&bad).is_err(), "{}", bad);
        }
    }

    /// Time: `@name ± offset` in any spacing is accepted and normalised, resolves with
    /// a warning exactly when clamped, and a dangling sign is a parse error.
    #[test]
    fn name_near_misses(off in 0u32..1000, minus: bool, sp in prop::sample::select(vec!["", " ", "  "])) {
        let sign = if minus { '-' } else { '+' };
        let r = TimeRef::parse(&format!("@verse{sp}{sign}{sp}{off}")).unwrap();
        prop_assert_eq!(&r, &TimeRef::parse(&format!("@verse{sign}{off}")).unwrap());
        let signed = if minus { -f64::from(off) } else { f64::from(off) };
        prop_assert_eq!(r.name_offset(), Some(("verse", signed)));
        let t = r.resolve(&Song).unwrap();
        let want = 10.0 + signed;
        prop_assert_eq!(t.value.secs(), want.clamp(0.0, 300.0));
        prop_assert_eq!(t.warning.is_some(), !(0.0..=300.0).contains(&want));
        let dangling = format!("@verse{sp}{sign}{sp}");
        prop_assert!(TimeRef::parse(&dangling).is_err(), "{}", dangling);
    }
}
