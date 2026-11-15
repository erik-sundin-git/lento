// SPDX-License-Identifier: GPL-3.0-or-later
//! SPEC-PLAY-001 AC6: mono stays mono (live playback duplicates it to both ears, export keeps
//! it mono, SPEC-EXP-003 AC3); more than two channels are downmixed to stereo at decode time.
//! Files are generated here: 16-bit PCM WAV, with a channel mask when extensible.

#![allow(clippy::unwrap_used)]

use slowdown_decode::open;

const RATE: u32 = 8000;
const FRAMES: usize = 4000;
const AMP: i16 = 16000;

/// A WAV with `ch` channels where channel `hot` holds a constant `AMP` and the rest are silent.
fn wav(ch: u16, mask: Option<u32>, hot: usize) -> std::path::PathBuf {
    let mut b = Vec::new();
    let data = FRAMES * usize::from(ch) * 2;
    let fmt_len: u32 = if mask.is_some() { 40 } else { 16 };
    b.extend(b"RIFF");
    b.extend((4 + 8 + fmt_len + 8 + data as u32).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(fmt_len.to_le_bytes());
    b.extend((if mask.is_some() { 0xFFFEu16 } else { 1 }).to_le_bytes());
    b.extend(ch.to_le_bytes());
    b.extend(RATE.to_le_bytes());
    b.extend((RATE * u32::from(ch) * 2).to_le_bytes());
    b.extend((ch * 2).to_le_bytes());
    b.extend(16u16.to_le_bytes());
    if let Some(m) = mask {
        b.extend(22u16.to_le_bytes());
        b.extend(16u16.to_le_bytes());
        b.extend(m.to_le_bytes());
        // KSDATAFORMAT_SUBTYPE_PCM
        b.extend([
            1, 0, 0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xAA, 0, 0x38, 0x9B, 0x71,
        ]);
    }
    b.extend(b"data");
    b.extend((data as u32).to_le_bytes());
    for _ in 0..FRAMES {
        for c in 0..usize::from(ch) {
            b.extend((if c == hot { AMP } else { 0 }).to_le_bytes());
        }
    }
    // Unique per call: tests run in parallel and each deletes its file after decoding.
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let name = format!("slowdown-ch{ch}-{hot}-{}-{n}.wav", std::process::id());
    let p = std::env::temp_dir().join(name);
    std::fs::write(&p, b).unwrap();
    p
}

/// Decode and return the channel count and the values of one frame in the middle.
fn mid_frame(path: &std::path::Path) -> (u16, Vec<f32>) {
    let pcm = open(path).unwrap().decode(|_| {}).unwrap();
    std::fs::remove_file(path).ok();
    let v = pcm.to_interleaved();
    let ch = usize::from(pcm.channels());
    (pcm.channels(), v[1000 * ch..1001 * ch].to_vec())
}

const A: f32 = AMP as f32 / 32768.0;
const C: f32 = A * std::f32::consts::FRAC_1_SQRT_2;
const MASK_51: u32 = 0x3F; // FL FR FC LFE BL BR

fn close(got: &[f32], want: &[f32]) {
    let ok = got.iter().zip(want).all(|(g, w)| (g - w).abs() < 1e-3);
    assert!(ok, "{got:?} != {want:?}");
}

#[test]
fn mono_stays_one_channel() {
    let (ch, f) = mid_frame(&wav(1, None, 0));
    assert_eq!(ch, 1);
    close(&f, &[A]);
}

#[test]
fn five_one_front_left_right_and_centre() {
    for (hot, want) in [(0, [A, 0.0]), (1, [0.0, A]), (2, [C, C])] {
        let (ch, f) = mid_frame(&wav(6, Some(MASK_51), hot));
        assert_eq!(ch, 2, "channel {hot}");
        close(&f, &want);
    }
}

#[test]
fn five_one_lfe_and_surrounds_are_dropped() {
    for hot in [3, 4, 5] {
        let (ch, f) = mid_frame(&wav(6, Some(MASK_51), hot));
        assert_eq!(ch, 2);
        close(&f, &[0.0, 0.0]);
    }
}

#[test]
fn position_not_index_decides_the_mapping() {
    // Mask FL FR BL BR (quad): channel 2 is a rear speaker, not the centre.
    let (_, f) = mid_frame(&wav(4, Some(0x33), 2));
    close(&f, &[0.0, 0.0]);
    let (ch, f) = mid_frame(&wav(4, Some(0x33), 1));
    assert_eq!(ch, 2);
    close(&f, &[0.0, A]);
}

#[test]
fn surround_only_layout_falls_back_to_index_order() {
    // Mask BL BR SL SR: no front or centre channel; never decode to silence.
    let (ch, f) = mid_frame(&wav(4, Some(0x630), 0));
    assert_eq!(ch, 2);
    close(&f, &[A, 0.0]);
}

#[test]
fn six_channels_without_mask_assume_five_one_order() {
    let (ch, f) = mid_frame(&wav(6, None, 2));
    assert_eq!(ch, 2);
    close(&f, &[C, C]);
}
