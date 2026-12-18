// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared plain data types (speed, pitch, time, loops, markers).
//!
//! The parsers here are shared by the CLI, the GUI and IPC, so every
//! front end accepts the same syntax (`docs/spec/README.md`).

mod loops;
mod pitch;
mod quality;
mod speed;
mod stem;
mod tempo;
mod time;

pub use loops::{LoopRegion, MIN_LOOP_SECS, Marker};
pub use pitch::Pitch;
pub use quality::{Quality, StretchEngineKind};
pub use speed::Speed;
pub use stem::{StemLevel, resolve_nested, stem_parent, stem_parents};
pub use tempo::{SnapUnit, TempoGrid, tap_tempo};
pub use time::{ResolveError, SamplePos, Time, TimeContext, TimeDisplay, TimeRef, validate_name};

use std::fmt;

/// A value that may have been clamped into its valid range.
#[derive(Debug, Clone, PartialEq)]
pub struct Clamped<T> {
    /// The value actually used, always in range.
    pub value: T,
    /// Set when the requested value was out of range.
    pub warning: Option<RangeWarning>,
}

impl<T> Clamped<T> {
    /// A value that was already in range.
    pub fn ok(value: T) -> Self {
        Self {
            value,
            warning: None,
        }
    }
}

/// Reports that an out-of-range value was clamped (`SPEC-CLI-003` AC2).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RangeWarning {
    /// What kind of value it was, e.g. `"speed"`.
    pub what: &'static str,
    /// The requested value, formatted.
    pub requested: String,
    /// The clamped value that is used instead, formatted.
    pub used: String,
}

impl fmt::Display for RangeWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            what,
            requested,
            used,
        } = self;
        write!(f, "{what} {requested} is out of range; using {used}")
    }
}

/// A value that could not be parsed at all.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid {what} `{input}`: {reason}")]
pub struct ParseError {
    /// What kind of value it was, e.g. `"pitch"`.
    pub what: &'static str,
    /// The text as given.
    pub input: String,
    /// Why it was rejected.
    pub reason: &'static str,
}

impl ParseError {
    fn new(what: &'static str, input: &str, reason: &'static str) -> Self {
        Self {
            what,
            input: input.to_owned(),
            reason,
        }
    }
}

/// Parses a plain finite decimal number (no exponent, no `inf`/`nan`).
fn parse_decimal(s: &str) -> Option<f64> {
    split_decimal(s).and(s.parse().ok())
}

/// Splits `[+-]digits[.digits]` into (negative, integer part, fraction part).
fn split_decimal(s: &str) -> Option<(bool, &str, &str)> {
    let (neg, body) = match s.strip_prefix('-') {
        Some(b) => (true, b),
        None => (false, s.strip_prefix('+').unwrap_or(s)),
    };
    let (int, frac) = body.split_once('.').unwrap_or((body, ""));
    let digits = |p: &str| p.bytes().all(|b| b.is_ascii_digit());
    let ok = !(int.is_empty() && frac.is_empty()) && digits(int) && digits(frac);
    ok.then_some((neg, int, frac))
}

/// How [`parse_scaled`] rounds a value exactly halfway between two steps.
#[derive(Clone, Copy, PartialEq)]
enum Ties {
    AwayFromZero,
    TowardZero,
}

/// Parses a plain decimal into an integer count of `10^-scale` steps, using
/// only integer math so equal decimals always give equal results. Saturates.
fn parse_scaled(s: &str, scale: usize, ties: Ties) -> Option<i64> {
    let (neg, int, frac) = split_decimal(s)?;
    let kept = frac.bytes().chain(std::iter::repeat(b'0')).take(scale);
    let mut n = int.bytes().chain(kept).fold(0i64, |n, b| {
        n.saturating_mul(10).saturating_add(i64::from(b - b'0'))
    });
    let rest = frac.as_bytes().get(scale..).unwrap_or_default();
    let up = match rest.split_first() {
        Some((&b'5', tail)) => ties == Ties::AwayFromZero || tail.iter().any(|&b| b != b'0'),
        Some((&d, _)) => d > b'5',
        None => false,
    };
    n = n.saturating_add(i64::from(up));
    Some(if neg { -n } else { n })
}
