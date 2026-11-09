// SPDX-License-Identifier: GPL-3.0-or-later
//! Stretch quality modes (`SPEC-PLAY-040`, ADR 0001).

use crate::ParseError;
use std::{fmt, str::FromStr};

/// Stretch quality. The user-facing names are `best`, `balanced` and `fast`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Quality {
    /// `best`: Rubber Band R3 "finer", the default.
    #[default]
    Finer,
    /// `balanced`: Rubber Band R2 with mixed transients.
    R2Mixed,
    /// `fast`: Rubber Band R3 with the short window (lowest CPU and latency).
    Short,
}

impl Quality {
    /// The user-facing name used by the CLI, config and sessions.
    pub fn name(self) -> &'static str {
        match self {
            Quality::Finer => "best",
            Quality::R2Mixed => "balanced",
            Quality::Short => "fast",
        }
    }
}

impl FromStr for Quality {
    type Err = ParseError;

    /// Parses `best`, `balanced` or `fast`.
    fn from_str(s: &str) -> Result<Self, ParseError> {
        [Quality::Finer, Quality::R2Mixed, Quality::Short]
            .into_iter()
            .find(|q| q.name() == s.trim())
            .ok_or_else(|| ParseError::new("quality", s, "expected best, balanced or fast"))
    }
}

impl fmt::Display for Quality {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}
