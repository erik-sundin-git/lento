// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared plain data types (speed, pitch, time, loops, markers).
//!
//! The parsers here are shared by the CLI, the GUI and IPC, so every
//! front end accepts the same syntax (`docs/spec/README.md`).

mod pitch;
mod quality;
mod speed;
mod time;

pub use pitch::Pitch;
pub use quality::Quality;
pub use speed::Speed;
pub use time::{ResolveError, SamplePos, Time, TimeContext, TimeRef};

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
    let digits = s.strip_prefix(['+', '-']).unwrap_or(s);
    let ok = !digits.is_empty()
        && digits.chars().any(|c| c.is_ascii_digit())
        && digits.chars().all(|c| c.is_ascii_digit() || c == '.')
        && digits.matches('.').count() <= 1;
    if ok { s.parse().ok() } else { None }
}
