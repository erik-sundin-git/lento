// SPDX-License-Identifier: GPL-3.0-or-later
//! `mix_stems` (SPEC-DSP-041 AC5/AC6): the export's stem mix is the 16-bit stems summed at
//! their levels, for any count (3 and 5 here). That it renders like live playback is
//! tested in the engine (`src/audio/stems_tests.rs`).
#![allow(clippy::unwrap_used)]

use lento_render::{StemLevel, StemPcm, mix_stems};

const SR: u32 = 48_000;

/// `n` stereo stems of 1000 frames: stem `k` is a ramp scaled by `k + 1`.
fn stems(n: usize) -> Vec<Vec<f32>> {
    (0..n)
        .map(|k| {
            (0..2000)
                .map(|i| (k + 1) as f32 * (i as f32 / 2000.0 - 0.5) * 0.1)
                .collect()
        })
        .collect()
}

fn q(x: f32) -> f32 {
    (x * 32768.0).round().clamp(-32768.0, 32767.0) / 32768.0
}

#[test]
fn mix_stems_sums_the_16_bit_stems_at_their_levels() {
    for n in [3, 5] {
        let s = stems(n);
        let refs: Vec<&[f32]> = s.iter().map(Vec::as_slice).collect();
        let mut out = vec![0.0f32; 2000];
        let pcm = StemPcm::from_f32(&refs, SR, 2).unwrap();
        let neutral = mix_stems(&pcm, &[]).unwrap();
        assert_eq!((neutral.sample_rate(), neutral.channels()), (SR, 2));
        assert_eq!(neutral.length(), Some(1000));
        neutral.read(0, &mut out);
        for (i, v) in out.iter().enumerate() {
            let sum: f32 = s.iter().map(|x| q(x[i])).sum();
            assert!((v - sum).abs() < 1e-6, "{n} stems, sample {i}");
        }
        // Solo the last stem: only it plays, at its gain (−6 dB).
        let mut levels = vec![StemLevel::default(); n];
        levels[n - 1] = StemLevel {
            gain_db: -6.0,
            mute: false,
            solo: true,
        };
        levels[0].mute = true;
        mix_stems(&pcm, &levels).unwrap().read(0, &mut out);
        let g = 10f32.powf(-6.0 / 20.0);
        for (i, v) in out.iter().enumerate() {
            assert!(
                (v - g * q(s[n - 1][i])).abs() < 1e-6,
                "{n} stems, solo, sample {i}"
            );
        }
    }
    assert!(StemPcm::from_f32(&[&[0.0; 4], &[0.0; 6]], SR, 2).is_err());
}
