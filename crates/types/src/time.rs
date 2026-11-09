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

    /// The nearest frame at `rate` Hz, ties rounding up; negative or NaN
    /// times give frame 0. Whole milliseconds use integer math, so ties such
    /// as 5 ms at 44.1 kHz (220.5 frames) are exact.
    pub fn to_sample_pos(self, rate: u32) -> SamplePos {
        let ms = (self.0 * 1000.0).round();
        if (self.0 * 1000.0 - ms).abs() < 1e-6 && ms > 0.0 && ms < 1e15 {
            let frames = (ms as u128 * u128::from(rate) + 500) / 1000;
            return SamplePos(frames as u64);
        }
        SamplePos((self.0 * f64::from(rate)).round().max(0.0) as u64)
    }

    /// Shows this time as `h:mm:ss.fff` when `duration` is an hour or more,
    /// so every position in a long song has the same layout.
    pub fn display_with_duration(self, duration: Time) -> TimeDisplay {
        TimeDisplay {
            time: self,
            hours: duration.0 >= 3600.0,
        }
    }
}

/// A [`Time`] formatted for a song of a given length; see [`Time::display_with_duration`].
#[derive(Debug, Clone, Copy)]
pub struct TimeDisplay {
    time: Time,
    hours: bool,
}

impl fmt::Display for TimeDisplay {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_time(f, self.time.0, self.hours)
    }
}

impl fmt::Display for Time {
    /// Shows `m:ss.fff`, or `h:mm:ss.fff` from one hour on; NaN shows `--:--`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write_time(f, self.0, false)
    }
}

fn write_time(f: &mut fmt::Formatter<'_>, secs: f64, force_hours: bool) -> fmt::Result {
    if !secs.is_finite() {
        return f.write_str("--:--");
    }
    let ms = (secs * 1000.0).round();
    if ms < 0.0 {
        write!(f, "-")?;
    }
    let ms = ms.abs() as u64;
    let (h, m, s, frac) = (ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000);
    if h > 0 || force_hours {
        write!(f, "{h}:{m:02}:{s:02}.{frac:03}")
    } else {
        write!(f, "{m}:{s:02}.{frac:03}")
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
    /// `@name` or `@name+2.0`: the text after `@` in normal form, with no
    /// space around a trailing offset (`@verse +2.0` gives `verse+2`). Resolving
    /// tries the whole text as a name first, then splits off a trailing offset;
    /// [`TimeRef::name_offset`] gives the split.
    Name(String),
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

/// Splits `s` at its last `+`/`-` when what follows is a plain decimal,
/// giving the trimmed prefix and the signed offset (`verse +2` → `verse`, 2).
fn split_offset(s: &str) -> Option<(&str, f64)> {
    let i = s.rfind(['+', '-'])?;
    let suffix = s[i + 1..].trim();
    if suffix.starts_with(['+', '-']) {
        return None;
    }
    let off = parse_decimal(suffix)?;
    // `-0` is +0.0, so `@verse-0` and `@verse+0` are equal.
    let off = if s[i..].starts_with('-') && off != 0.0 {
        -off
    } else {
        off.abs()
    };
    Some((s[..i].trim(), off))
}

/// A marker number, if `s` is all digits.
fn marker_number(s: &str) -> Option<Result<usize, &'static str>> {
    let digits = !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    digits.then(|| match s.parse::<usize>() {
        Ok(0) => Err("marker numbers start at 1"),
        Ok(n) => Ok(n),
        Err(_) => Err("marker number too large"),
    })
}

/// Checks a new marker or loop name so `@name` always finds it: not empty,
/// no surrounding spaces, not all digits (`@3` is marker 3), and not ending
/// in an offset such as `-2` or `+0.5`.
pub fn validate_name(name: &str) -> Result<(), ParseError> {
    let err = |reason| Err(ParseError::new("name", name, reason));
    if name.trim().is_empty() || name.trim() != name {
        return err("must not be empty or start or end with a space");
    }
    if marker_number(name).is_some() {
        return err("must not be a number (`@3` means marker 3)");
    }
    if split_offset(name).is_some() {
        return err("must not end in an offset such as `-2` or `+0.5`");
    }
    if name.ends_with(['+', '-']) {
        return err("must not end in `+` or `-`");
    }
    Ok(())
}

/// The normal form of `@name+offset`: no space around the sign, and the offset
/// written in its shortest form (`2.0` → `2`) and dropped when zero, so equal references
/// compare equal.
fn normal_name(head: &str, off: f64, body: &str) -> String {
    // A zero offset is dropped: `@verse+0` is `@verse`.
    if split_offset(body).is_none() || off == 0.0 {
        return head.to_owned();
    }
    let sign = if off.is_sign_negative() { '-' } else { '+' };
    format!("{head}{sign}{}", off.abs())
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
    /// Spaces around names and offsets are allowed: `@verse +2`, `start - 2`.
    pub fn parse(input: &str) -> Result<TimeRef, ParseError> {
        let err = |reason| ParseError::new("time", input, reason);
        let s = input.trim();
        if let Some(body) = s.strip_prefix('@') {
            let body = body.trim();
            let (head, off) = split_offset(body).unwrap_or((body, 0.0));
            if head.is_empty() {
                return Err(err("expected a name or marker number after `@`"));
            }
            if head.ends_with(['+', '-']) {
                return Err(err("expected an offset after `+` or `-`"));
            }
            return match marker_number(head) {
                Some(n) => n.map(|n| TimeRef::Marker(n, off)).map_err(err),
                None => Ok(TimeRef::Name(normal_name(head, off, body))),
            };
        }
        let (word, off) = split_offset(s).unwrap_or((s, 0.0));
        match word.to_ascii_lowercase().as_str() {
            "start" => return Ok(TimeRef::Start(off)),
            "end" => return Ok(TimeRef::End(off)),
            _ => {}
        }
        parse_clock(s)
            .map(TimeRef::Seconds)
            .ok_or_else(|| err("expected seconds, m:ss.fff, h:mm:ss.fff, start, end or @name"))
    }

    /// For [`TimeRef::Name`], the name and the offset in seconds, splitting off a
    /// trailing offset (`@verse+2` gives `("verse", 2.0)`, `@a-b` gives `("a-b", 0.0)`).
    /// Names never end in an offset ([`validate_name`]), so this is what `--loop @name`
    /// looks up. Other variants give `None`.
    pub fn name_offset(&self) -> Option<(&str, f64)> {
        match self {
            TimeRef::Name(body) => Some(split_offset(body).unwrap_or((body, 0.0))),
            _ => None,
        }
    }

    /// Resolves against `ctx`, clamping into `[0, duration]` with a warning.
    pub fn resolve(&self, ctx: &impl TimeContext) -> Result<Clamped<Time>, ResolveError> {
        let t = match self {
            TimeRef::Seconds(s) => *s,
            TimeRef::Start(off) => *off,
            TimeRef::End(off) => ctx.duration().0 + off,
            TimeRef::Name(body) => match ctx.named(body) {
                Some(t) => t.0,
                None => {
                    let unknown = || ResolveError::UnknownName(body.clone());
                    let (name, off) = split_offset(body).ok_or_else(unknown)?;
                    ctx.named(name).ok_or_else(unknown)?.0 + off
                }
            },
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
