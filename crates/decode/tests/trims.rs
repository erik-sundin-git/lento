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

/// AAC-LC in MP4 (FFmpeg's encoder and muxer): the edit list's 1024 priming frames and the
/// end padding are cut; also for AAC audio in an mp4 video, where the track's own edit list
/// applies.
#[test]
fn aac_mp4_edit_list() {
    let Some(r) = reference() else { return };
    for name in ["aac_lc", "video_aac"] {
        let Some(pcm) = decode(name) else { return };
        assert_matches_reference(name, &pcm, &r, FRAMES as u64);
    }
}

/// AAC-LC from the FDK encoder: no edit list, the 2048-frame delay and the length come from
/// `iTunSMPB`.
#[test]
fn aac_itunsmpb() {
    let (Some(r), Some(pcm)) = (reference(), decode("aac_lc_fdk")) else {
        return;
    };
    assert_matches_reference("aac_lc_fdk", &pcm, &r, FRAMES as u64);
}

/// Raw ADTS has no metadata: the standard 1024 priming frames are cut, so the timing is
/// exact, but the encoder's end padding cannot be known and stays (480000 frames + 1024
/// priming round up to 470 frames of 1024; FFmpeg keeps both).
#[test]
fn aac_adts() {
    let (Some(r), Some(pcm)) = (reference(), decode("aac_lc_adts")) else {
        return;
    };
    assert_matches_reference("aac_lc_adts", &pcm, &r, 470 * 1024 - 1024);
}
