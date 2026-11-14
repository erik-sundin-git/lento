// SPDX-License-Identifier: GPL-3.0-or-later
//! Practice helpers shared by the frontends: the tempo grid with its snap unit, typed spans
//! (`2`, `1b`, `1bar`) and the time context that resolves `@name` and `@3` (SPEC-LOOP-030).

use slowdown_session::Session;
use slowdown_types::{SnapUnit, TempoGrid, Time, TimeContext};

/// Tempo grid plus the snap unit (`None` = snapping off).
#[derive(Debug, Clone, Copy)]
pub struct Grid {
    pub grid: TempoGrid,
    pub snap: Option<SnapUnit>,
}

/// Resolves `@name` and `@3` against the session's markers.
#[derive(Debug)]
pub struct Ctx<'a> {
    pub duration: Time,
    pub session: Option<&'a Session>,
}

impl TimeContext for Ctx<'_> {
    fn duration(&self) -> Time {
        self.duration
    }
    fn named(&self, name: &str) -> Option<Time> {
        let m = self.session?.markers.iter().find(|m| m.label == name)?;
        Some(Time::from_secs(m.t))
    }
    fn marker(&self, number: usize) -> Option<Time> {
        self.session?.marker_number(number).map(Time::from_secs)
    }
}

/// `SECONDS`, `Nb` (beats) or `Nbar`; beats and bars need a tempo grid. The error is the
/// message for the user.
pub fn parse_span(v: &str, flag: &str, grid: Option<&Grid>) -> Result<f64, String> {
    let v = v.trim();
    let (num, unit) = match v.strip_suffix("bar") {
        Some(n) => (n, Some(SnapUnit::Bar)),
        None => match v.strip_suffix('b') {
            Some(n) => (n, Some(SnapUnit::Beat)),
            None => (v, None),
        },
    };
    let n: f64 = num
        .trim()
        .parse()
        .ok()
        .filter(|n: &f64| n.is_finite() && *n >= 0.0)
        .ok_or_else(|| format!("bad {flag} {v:?}: use SECONDS, Nb or Nbar"))?;
    let Some(unit) = unit else { return Ok(n) };
    let g = grid.ok_or_else(|| format!("{flag} {v:?} needs a tempo (--bpm or a stored grid)"))?;
    let beats = match unit {
        SnapUnit::Beat => n,
        SnapUnit::Bar => n * f64::from(g.grid.beats_per_bar()),
    };
    Ok(beats * g.grid.beat_len())
}

pub fn unit_name(u: SnapUnit) -> &'static str {
    match u {
        SnapUnit::Beat => "beat",
        SnapUnit::Bar => "bar",
    }
}

/// The label of the last marker at or before `t` (for the `{marker}` name field).
pub fn marker_before(s: &Session, t: f64) -> Option<String> {
    s.markers
        .iter()
        .filter(|m| m.t <= t)
        .max_by(|a, b| a.t.total_cmp(&b.t))
        .map(|m| m.label.clone())
}
