// SPDX-License-Identifier: GPL-3.0-or-later
//! M1-04b: per-format trim regressions against the WAV reference (SPEC-PLAY-001/002,
//! CLAUDE.md rule 4): lag 0, exact length, sample-accurate 5 s seek.

mod common;

use common::{assert_matches_reference, decode, left};
use slowdown_decode::{ErrorKind, open};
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

/// Ogg Opus with 2.5 ms packets (120 frames): the pre-skip is longer than the first packet,
/// which the libopus adapter does not handle; our trim layer drops the remainder.
#[test]
fn opus_pre_skip_longer_than_first_packet() {
    let (Some(r), Some(pcm)) = (reference(), decode("opus_short_frames")) else {
        return;
    };
    assert_matches_reference("opus_short_frames", &pcm, &r, FRAMES as u64);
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

/// Review follow-up: HE-AAC whose config says nothing about SBR (implicit signalling) is
/// still refused, because the decoder rate is half the container's. Made by clearing the
/// sbrPresentFlag in the FFmpeg-remuxed file's AudioSpecificConfig.
#[test]
fn he_aac_implicit_sbr_is_refused() {
    let Some(path) = slowdown_testkit::fixture("he_aac_ffmux") else {
        return;
    };
    let explicit = open(&path).expect_err("signalled HE-AAC");
    assert!(matches!(explicit.kind, ErrorKind::HeAac), "{explicit}");
    let mut bytes = std::fs::read(&path).expect("read");
    let asc = [0x13, 0x10, 0x56, 0xe5, 0x98]; // LC 24 kHz + sync extension, SBR present
    let at = bytes
        .windows(asc.len())
        .position(|w| w == asc)
        .expect("fdkaac's AudioSpecificConfig");
    bytes[at + 4] = 0x18; // sbrPresentFlag = 0
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("decode-trims");
    std::fs::create_dir_all(&dir).expect("scratch dir");
    let patched = dir.join("he_aac_implicit.m4a");
    std::fs::write(&patched, bytes).expect("write");
    let implicit = open(&patched).expect_err("implicit HE-AAC");
    assert!(matches!(implicit.kind, ErrorKind::HeAac), "{implicit}");
    assert!(implicit.to_string().contains("FFmpeg"), "{implicit}");
}

/// Matroska/WebM: the end padding Symphonia leaves (+832 Vorbis, +648 Opus) is cut by the
/// last block's `DiscardPadding`; the start was already right.
#[test]
fn matroska_end_padding() {
    let Some(r) = reference() else { return };
    for name in ["vorbis_mka", "opus_webm"] {
        let Some(pcm) = decode(name) else { return };
        assert_matches_reference(name, &pcm, &r, FRAMES as u64);
    }
}
