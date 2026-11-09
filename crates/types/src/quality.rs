// SPDX-License-Identifier: GPL-3.0-or-later
//! Stretch quality modes (`SPEC-PLAY-040`, ADR 0001).

use crate::ParseError;
use std::{fmt, str::FromStr};

/// Stretch quality, named as the user sees it (`SPEC-PLAY-040`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Quality {
    /// `best`: highest quality, the default.
    #[default]
    Best,
    /// `balanced`: lower CPU, slightly lower quality.
    Balanced,
    /// `fast`: lowest CPU and latency.
    Fast,
}

/// The time-stretch engine setup behind a quality mode. Mirrors
/// `slowdown_dsp::RubberBandEngine` one to one, so dsp can map it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StretchEngineKind {
    /// Rubber Band R3 "finer", standard window.
    R3Finer,
    /// Rubber Band R3 with the short window.
    R3Short,
    /// Rubber Band R2 with mixed transients.
    R2Mixed,
}

impl Quality {
    /// Every mode, in display order.
    pub const ALL: [Quality; 3] = [Quality::Best, Quality::Balanced, Quality::Fast];

    /// The user-facing name used by the CLI, config and sessions.
    pub fn name(self) -> &'static str {
        match self {
            Quality::Best => "best",
            Quality::Balanced => "balanced",
            Quality::Fast => "fast",
        }
    }

    /// The engine behind this mode. This is the only place the mapping lives;
    /// the owner has not settled `balanced` yet (ADR 0001).
    pub fn engine(self) -> StretchEngineKind {
        match self {
            Quality::Best => StretchEngineKind::R3Finer,
            Quality::Balanced => StretchEngineKind::R2Mixed,
            Quality::Fast => StretchEngineKind::R3Short,
        }
    }
}

impl FromStr for Quality {
    type Err = ParseError;

    /// Parses `best`, `balanced` or `fast`.
    fn from_str(s: &str) -> Result<Self, ParseError> {
        Quality::ALL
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
