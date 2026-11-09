// SPDX-License-Identifier: GPL-3.0-or-later
//! M1-04b: per-format trim regressions against the WAV reference (SPEC-PLAY-001/002,
//! CLAUDE.md rule 4): lag 0, exact length, sample-accurate 5 s seek.

mod common;

use common::{assert_matches_reference, decode, left};
use slowdown_testkit::fixtures::FRAMES;

fn reference() -> Option<Vec<f32>> {
    decode("ref").map(|p| left(&p))
}

/// Ogg Opus: the 312-frame pre-skip and the 648-frame end padding are removed. ADR 0002's
/// +312-frame seek error was in Symphonia's container seek, which we never use: seeks index
/// the decoded buffer, so a correct timeline makes them exact.
#[test]
fn opus_ogg() {
    let (Some(r), Some(pcm)) = (reference(), decode("opus")) else {
        return;
    };
    assert_matches_reference("opus", &pcm, &r, FRAMES as u64);
}
