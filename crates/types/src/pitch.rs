// SPDX-License-Identifier: GPL-3.0-or-later
//! Pitch shift (`SPEC-PLAY-030`).

use crate::{Clamped, ParseError, RangeWarning, parse_decimal};
use std::fmt;

/// A pitch shift, held as total cents in −1250…+1250.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Pitch {
    cents: i16,
}

impl Pitch {
    /// The largest shift in either direction, in cents (12 st + 50 c).
    pub const MAX_CENTS: i32 = 1250;
    /// No shift.
    pub const ZERO: Pitch = Pitch { cents: 0 };

    /// Builds a pitch from total cents, clamped to ±1250.
    pub fn from_cents(total: i32) -> Clamped<Pitch> {
        let clamped = total.clamp(-Self::MAX_CENTS, Self::MAX_CENTS);
        let value = Pitch {
            cents: clamped as i16,
        };
        let warning = (clamped != total).then(|| RangeWarning {
            what: "pitch",
            requested: format!("{total} cents"),
            used: value.to_string(),
        });
        Clamped { value, warning }
    }

    /// Builds a pitch from semitones and cents, `100 × semitones + cents`.
    pub fn from_parts(semitones: i32, cents: i32) -> Clamped<Pitch> {
        Self::from_cents(semitones.saturating_mul(100).saturating_add(cents))
    }

    /// The total shift in cents.
    pub fn total_cents(self) -> i32 {
        i32::from(self.cents)
    }

    /// Whole semitones: total / 100 rounded half toward zero (`SPEC-PLAY-030` AC4).
    pub fn semitones(self) -> i32 {
        let t = self.total_cents();
        let (q, r) = (t / 100, t % 100);
        if r.abs() > 50 { q + t.signum() } else { q }
    }

    /// Fine cents in −50…+50, the remainder after [`Pitch::semitones`].
    pub fn cents(self) -> i32 {
        self.total_cents() - 100 * self.semitones()
    }

    /// The frequency ratio, `2^(cents / 1200)`.
    pub fn ratio(self) -> f64 {
        (f64::from(self.cents) / 1200.0).exp2()
    }

    /// Parses `-2st+15c`, `+3st`, `-35c`, a fractional semitone count such
    /// as `-1.85`, or the display form `−2 st +15 c`.
    pub fn parse(input: &str) -> Result<Clamped<Pitch>, ParseError> {
        let err = |reason| ParseError::new("pitch", input, reason);
        let s = input.replace('\u{2212}', "-");
        let mut rest = s.trim_start();
        let (mut semis, mut cents) = (None, None);
        while !rest.is_empty() {
            let sign_len = usize::from(rest.starts_with(['+', '-']));
            let num_len = rest[sign_len..]
                .find(|c: char| !(c.is_ascii_digit() || c == '.'))
                .map_or(rest.len(), |i| i + sign_len);
            let n = parse_decimal(&rest[..num_len]).ok_or_else(|| err("expected a number"))?;
            rest = rest[num_len..].trim_start();
            let (slot, twice) = if let Some(r) = rest.strip_prefix('c') {
                rest = r;
                (&mut cents, "cents given twice")
            } else {
                rest = rest.strip_prefix("st").unwrap_or(rest);
                (&mut semis, "semitones given twice")
            };
            if slot.replace(n).is_some() {
                return Err(err(twice));
            }
            rest = rest.trim_start();
        }
        if semis.is_none() && cents.is_none() {
            return Err(err("expected e.g. -2st+15c, -1.85 or +50c"));
        }
        let total = semis.unwrap_or(0.0) * 100.0 + cents.unwrap_or(0.0);
        // Saturating float-to-int cast; the clamp then reports the warning.
        Ok(Self::from_cents(total.round() as i32))
    }
}

fn signed(f: &mut fmt::Formatter<'_>, n: i32, minus: char) -> fmt::Result {
    match n {
        0 => write!(f, "0"),
        n if n > 0 => write!(f, "+{n}"),
        n => write!(f, "{minus}{}", n.unsigned_abs()),
    }
}

impl fmt::Display for Pitch {
    /// Shows `−2 st +15 c`; the alternate form `{:#}` gives the CLI form `-2st+15c`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if f.alternate() {
            signed(f, self.semitones(), '-')?;
            write!(f, "st")?;
            signed(f, self.cents(), '-')?;
            write!(f, "c")
        } else {
            signed(f, self.semitones(), '\u{2212}')?;
            write!(f, " st ")?;
            signed(f, self.cents(), '\u{2212}')?;
            write!(f, " c")
        }
    }
}
