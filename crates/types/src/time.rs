// SPDX-License-Identifier: GPL-3.0-or-later
//! Source time and the shared time syntax (`docs/spec/README.md`).

use crate::{Clamped, ParseError, RangeWarning, parse_decimal};
use std::fmt;

/// A position in seconds of the original song (source time).
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Default)]
pub struct Time(f64);

impl Time {
    /// The start of the song.
    pub const ZERO: Time = Time(0.0);

    /// A time from seconds of source time.
    pub fn from_secs(secs: f64) -> Time {
        Time(secs)
    }

    /// Seconds of source time.
    pub fn secs(self) -> f64 {
        self.0
    }

    /// The nearest frame at `rate` Hz; negative times give frame 0.
    pub fn to_sample_pos(self, rate: u32) -> SamplePos {
        SamplePos((self.0 * f64::from(rate)).round().max(0.0) as u64)
    }
}

impl fmt::Display for Time {
    /// Shows `m:ss.fff`, or `h:mm:ss.fff` from one hour on.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let ms = (self.0 * 1000.0).round();
        if ms < 0.0 {
            write!(f, "-")?;
        }
        let ms = ms.abs() as u64;
        let (h, m, s, frac) = (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000);
        if h > 0 {
            write!(f, "{h}:{m:02}:{s:02}.{frac:03}")
        } else {
            write!(f, "{m}:{s:02}.{frac:03}")
        }
    }
}

/// A frame index in the decoded source (frames, not interleaved samples).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct SamplePos(pub u64);

impl SamplePos {
    /// The source time of this frame at `rate` Hz.
    pub fn to_time(self, rate: u32) -> Time {
        Time(self.0 as f64 / f64::from(rate))
    }
}

/// A parsed but unresolved time, as typed by the user.
#[derive(Debug, Clone, PartialEq)]
pub enum TimeRef {
    /// Seconds, from `83.5`, `1:23.450` or `1:02:03.250`.
    Seconds(f64),
    /// `start`, plus an offset in seconds.
    Start(f64),
    /// `end`, plus an offset in seconds.
    End(f64),
    /// `@name`, a marker or loop name, plus an offset in seconds.
    Name(String, f64),
    /// `@3`, a 1-based marker number in time order, plus an offset in seconds.
    Marker(usize, f64),
}

/// What a [`TimeRef`] is resolved against: the loaded song.
pub trait TimeContext {
    /// The song's duration.
    fn duration(&self) -> Time;
    /// The time of the marker or loop called `name`.
    fn named(&self, name: &str) -> Option<Time>;
    /// The time of marker `number`, 1-based in time order.
    fn marker(&self, number: usize) -> Option<Time>;
}

/// A [`TimeRef`] names something the song doesn't have.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ResolveError {
    /// No marker or loop has this name.
    #[error("no marker or loop named `{0}`")]
    UnknownName(String),
    /// There are fewer markers than this number.
    #[error("there is no marker number {0}")]
    NoMarker(usize),
}

/// Splits a trailing `+2.0` / `-0.5` offset off `s`, if there is one.
fn split_offset(s: &str) -> (&str, f64) {
    let split = s.rfind(['+', '-']).filter(|&i| i > 0);
    let parsed = split.and_then(|i| Some((i, parse_decimal(&s[i..])?)));
    parsed.map_or((s, 0.0), |(i, off)| (&s[..i], off))
}

/// Parses `83.5`, `1:23.450` or `1:02:03.250` into seconds.
fn parse_clock(s: &str) -> Option<f64> {
    let (neg, body) = s.strip_prefix('-').map_or((false, s), |b| (true, b));
    let parts: Vec<&str> = body.split(':').collect();
    let (last, lead) = parts.split_last()?;
    if lead.is_empty() {
        return parse_decimal(s);
    }
    // Leading fields are whole numbers; all but the first have two digits and are < 60.
    let mut secs = 0.0;
    for (i, p) in lead.iter().enumerate() {
        let whole = !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
        let v: f64 = p.parse().ok().filter(|_| whole)?;
        if lead.len() > 2 || (i > 0 && (p.len() != 2 || v >= 60.0)) {
            return None;
        }
        secs = secs * 60.0 + v;
    }
    let ss =
        parse_decimal(last).filter(|v| *v < 60.0 && last.find('.').unwrap_or(last.len()) == 2)?;
    if last.starts_with(['+', '-']) {
        return None;
    }
    let total = secs * 60.0 + ss;
    Some(if neg { -total } else { total })
}

impl TimeRef {
    /// Parses the shared time syntax (`docs/spec/README.md`, "Time syntax").
    pub fn parse(input: &str) -> Result<TimeRef, ParseError> {
        let err = |reason| ParseError::new("time", input, reason);
        let s = input.trim();
        if let Some(body) = s.strip_prefix('@') {
            let (name, off) = split_offset(body);
            if name.is_empty() || name.starts_with(['+', '-']) {
                return Err(err("expected a name after `@`"));
            }
            if !name.bytes().all(|b| b.is_ascii_digit()) {
                return Ok(TimeRef::Name(name.to_owned(), off));
            }
            return match name.parse::<usize>() {
                Ok(0) => Err(err("marker numbers start at 1")),
                Ok(n) => Ok(TimeRef::Marker(n, off)),
                Err(_) => Err(err("marker number too large")),
            };
        }
        let (word, off) = split_offset(s);
        match word.to_ascii_lowercase().as_str() {
            "start" => return Ok(TimeRef::Start(off)),
            "end" => return Ok(TimeRef::End(off)),
            _ => {}
        }
        parse_clock(s)
            .map(TimeRef::Seconds)
            .ok_or_else(|| err("expected seconds, m:ss.fff, h:mm:ss.fff, start, end or @name"))
    }

    /// Resolves against `ctx`, clamping into `[0, duration]` with a warning.
    pub fn resolve(&self, ctx: &impl TimeContext) -> Result<Clamped<Time>, ResolveError> {
        let t = match self {
            TimeRef::Seconds(s) => *s,
            TimeRef::Start(off) => *off,
            TimeRef::End(off) => ctx.duration().0 + off,
            TimeRef::Name(name, off) => {
                let base = ctx.named(name);
                base.ok_or_else(|| ResolveError::UnknownName(name.clone()))?
                    .0
                    + off
            }
            TimeRef::Marker(n, off) => ctx.marker(*n).ok_or(ResolveError::NoMarker(*n))?.0 + off,
        };
        let used = t.clamp(0.0, ctx.duration().0.max(0.0));
        let warning = (used != t).then(|| RangeWarning {
            what: "time",
            requested: Time(t).to_string(),
            used: Time(used).to_string(),
        });
        Ok(Clamped {
            value: Time(used),
            warning,
        })
    }
}
