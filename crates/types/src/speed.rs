// SPDX-License-Identifier: GPL-3.0-or-later
//! Playback speed (`SPEC-PLAY-020`).

use crate::{Clamped, ParseError, RangeWarning, Ties, parse_scaled, split_decimal};
use std::fmt;

/// Speed as a percentage of the original tempo, 20.0%–200.0% in 0.1% steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Speed {
    /// Tenths of a percent, `200..=2000`.
    tenths: u16,
}

impl Speed {
    /// The slowest speed, 20%.
    pub const MIN: Speed = Speed { tenths: 200 };
    /// The fastest speed, 200%.
    pub const MAX: Speed = Speed { tenths: 2000 };
    /// The original tempo, 100%.
    pub const NORMAL: Speed = Speed { tenths: 1000 };

    /// Builds a speed from tenths of a percent (`755` = 75.5%), clamped. Exact: use it
    /// for in-code steps such as the speed trainer or a slider.
    pub fn from_tenths(tenths: i32) -> Clamped<Speed> {
        let clamped = tenths.clamp(200, 2000);
        let value = Speed {
            tenths: clamped as u16,
        };
        let warning = (clamped != tenths).then(|| RangeWarning {
            what: "speed",
            requested: format!(
                "{}{}.{}%",
                if tenths < 0 { "-" } else { "" },
                tenths.unsigned_abs() / 10,
                tenths.unsigned_abs() % 10
            ),
            used: value.to_string(),
        });
        Clamped { value, warning }
    }

    /// Tenths of a percent, `200..=2000` (`755` = 75.5%).
    pub fn tenths(self) -> i32 {
        i32::from(self.tenths)
    }

    /// Builds a speed from a percentage, rounded to 0.1% and clamped.
    ///
    /// Approximate: the value goes through floating point, so a value written exactly
    /// halfway between two 0.1% steps may round differently from [`Speed::parse`] of the
    /// same text. Use [`Speed::from_tenths`] when the exact step matters.
    pub fn from_percent(percent: f64) -> Clamped<Speed> {
        let tenths = (percent * 10.0).round();
        let clamped = tenths.clamp(200.0, 2000.0);
        // NaN fails both comparisons, so it falls back to 100%.
        let value = if clamped.is_nan() {
            Speed::NORMAL
        } else {
            Speed {
                tenths: clamped as u16,
            }
        };
        let warning = (clamped != tenths).then(|| RangeWarning {
            what: "speed",
            requested: format!("{percent:.1}%"),
            used: value.to_string(),
        });
        Clamped { value, warning }
    }

    /// Builds a speed from a ratio (`1.0` = 100%), rounded and clamped.
    ///
    /// Approximate, like [`Speed::from_percent`].
    pub fn from_ratio(ratio: f64) -> Clamped<Speed> {
        Self::from_percent(ratio * 100.0)
    }

    /// The speed in percent, e.g. `75.0`.
    pub fn percent(self) -> f64 {
        f64::from(self.tenths) / 10.0
    }

    /// The internal ratio `percent / 100`.
    pub fn ratio(self) -> f64 {
        f64::from(self.tenths) / 1000.0
    }

    /// Parses `75%`, `0.75x`, or a plain number: below 5 it is a ratio,
    /// otherwise a percentage (`SPEC-PLAY-020` AC4).
    pub fn parse(input: &str) -> Result<Clamped<Speed>, ParseError> {
        let err = |reason| ParseError::new("speed", input, reason);
        let s = input.trim();
        let (num, unit) = if let Some(n) = s.strip_suffix('%') {
            (n, Some(true))
        } else if let Some(n) = s.strip_suffix(['x', 'X']) {
            (n, Some(false))
        } else {
            (s, None)
        };
        let num = num.trim_end();
        let (neg, int, _) =
            split_decimal(num).ok_or_else(|| err("expected e.g. 75%, 0.75 or 0.75x"))?;
        let whole = int.trim_start_matches('0');
        let below_5 = neg || whole.len() < 2 && whole.parse::<u8>().unwrap_or(0) < 5;
        // Tenths of a percent are thousandths of the ratio: both forms use integer math.
        let scale = if unit.unwrap_or(!below_5) { 1 } else { 3 };
        let tenths = parse_scaled(num, scale, Ties::AwayFromZero).unwrap_or_default();
        let clamped = tenths.clamp(200, 2000);
        let value = Speed {
            tenths: clamped as u16,
        };
        let warning = (clamped != tenths).then(|| RangeWarning {
            what: "speed",
            requested: s.to_owned(),
            used: value.to_string(),
        });
        Ok(Clamped { value, warning })
    }
}

impl Default for Speed {
    fn default() -> Self {
        Speed::NORMAL
    }
}

impl fmt::Display for Speed {
    /// Shows one decimal, e.g. `75.0%`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}%", self.tenths / 10, self.tenths % 10)
    }
}
