// SPDX-License-Identifier: GPL-3.0-or-later
//! Integrated loudness (ITU-R BS.1770 / EBU R128, SPEC-DSP-040): K-weighting (a high shelf
//! and the RLB high-pass, coefficients computed for the sample rate), 400 ms blocks with 75 %
//! overlap, a -70 LUFS absolute gate and a -10 LU relative gate. Offline measurement only:
//! it allocates and must never run on an audio thread.

/// Level songs are brought to when loudness normalisation is on (SPEC-DSP-040).
pub const TARGET_LUFS: f64 = -16.0;

#[derive(Clone, Copy)]
struct Biquad {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

impl Biquad {
    fn run(&mut self, x: f64) -> f64 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// The two K-weighting stages for `rate` (BS.1770-4 analogue prototypes, bilinear transform).
fn k_weighting(rate: f64) -> [Biquad; 2] {
    let (f0, g, q) = (1681.974450955533, 3.999843853973347, 0.7071752369554196);
    let k = (std::f64::consts::PI * f0 / rate).tan();
    let vh = 10f64.powf(g / 20.0);
    let vb = vh.powf(0.4996667741545416);
    let a0 = 1.0 + k / q + k * k;
    let shelf = Biquad {
        b: [
            (vh + vb * k / q + k * k) / a0,
            2.0 * (k * k - vh) / a0,
            (vh - vb * k / q + k * k) / a0,
        ],
        a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
        z: [0.0; 2],
    };
    let (f1, q1) = (38.13547087602444, 0.5003270373238773);
    let k = (std::f64::consts::PI * f1 / rate).tan();
    let a0 = 1.0 + k / q1 + k * k;
    let hp = Biquad {
        b: [1.0, -2.0, 1.0],
        a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q1 + k * k) / a0],
        z: [0.0; 2],
    };
    [shelf, hp]
}

fn lufs(power: f64) -> f64 {
    -0.691 + 10.0 * power.log10()
}

/// Integrated loudness in LUFS of interleaved `samples`, or `None` for silence, material
/// shorter than one 400 ms block, or everything below the gates. All channels weigh 1 (mono and
/// stereo; 5.1 weights and the LFE are not handled). A partial last 100 ms sub-block is dropped.
pub fn integrated_lufs(samples: &[f32], channels: usize, rate: u32) -> Option<f64> {
    let ch = channels.max(1);
    let frames = samples.len() / ch;
    let step = (rate as usize / 10).max(1);
    if frames < 4 * step {
        return None;
    }
    // Mean-square energy of each 100 ms sub-block, summed over the channels.
    let mut filt = vec![k_weighting(f64::from(rate)); ch];
    let n_sub = frames / step;
    let mut sub = vec![0.0f64; n_sub];
    for (i, frame) in samples.chunks_exact(ch).enumerate().take(n_sub * step) {
        for (c, &x) in frame.iter().enumerate() {
            let [shelf, hp] = &mut filt[c];
            let y = hp.run(shelf.run(f64::from(x)));
            sub[i / step] += y * y;
        }
    }
    let blocks: Vec<f64> = sub
        .windows(4)
        .map(|w| w.iter().sum::<f64>() / (4 * step) as f64)
        .collect();
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    let above: Vec<f64> = blocks
        .iter()
        .copied()
        .filter(|&p| lufs(p) > -70.0)
        .collect();
    if above.is_empty() {
        return None;
    }
    let gate = lufs(mean(&above)) - 10.0;
    let kept: Vec<f64> = above.into_iter().filter(|&p| lufs(p) > gate).collect();
    (!kept.is_empty()).then(|| lufs(mean(&kept)))
}

/// Gain in dB that takes `samples` to `target` LUFS; `None` when the level is unmeasurable
/// (silence: no gain).
pub fn gain_to_target_db(samples: &[f32], channels: usize, rate: u32, target: f64) -> Option<f64> {
    integrated_lufs(samples, channels, rate).map(|l| target - l)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // Tests panic on purpose.
mod tests {
    use super::*;

    fn sine(hz: f64, dbfs: f64, secs: f64, rate: u32, ch: usize) -> Vec<f32> {
        let a = 10f64.powf(dbfs / 20.0);
        let n = (secs * f64::from(rate)) as usize;
        (0..n)
            .flat_map(|i| {
                let v =
                    (a * (std::f64::consts::TAU * hz * i as f64 / f64::from(rate)).sin()) as f32;
                std::iter::repeat_n(v, ch)
            })
            .collect()
    }

    #[test]
    fn reference_tone_reads_minus_23() {
        // EBU Tech 3341: stereo 1 kHz at -23 dBFS reads -23 LUFS (the -0.691 offset and the
        // +0.7 dB K-weighting gain at 1 kHz cancel).
        for rate in [44_100, 48_000, 96_000] {
            let l = integrated_lufs(&sine(1000.0, -23.0, 10.0, rate, 2), 2, rate).unwrap();
            assert!((l + 23.0).abs() < 0.1, "{rate}: {l}");
        }
    }

    #[test]
    fn level_changes_track_one_to_one() {
        let a = integrated_lufs(&sine(1000.0, -30.0, 5.0, 48_000, 2), 2, 48_000).unwrap();
        let b = integrated_lufs(&sine(1000.0, -20.0, 5.0, 48_000, 2), 2, 48_000).unwrap();
        assert!((b - a - 10.0).abs() < 0.05, "{a} {b}");
    }

    #[test]
    fn relative_gate_ignores_quiet_passage() {
        let mut v = sine(1000.0, -23.0, 10.0, 48_000, 2);
        v.extend(sine(1000.0, -50.0, 10.0, 48_000, 2));
        let l = integrated_lufs(&v, 2, 48_000).unwrap();
        assert!((l + 23.0).abs() < 0.2, "{l}");
    }

    #[test]
    fn silence_and_short_input_give_no_gain() {
        let z = vec![0.0; 48_000 * 2 * 3];
        assert_eq!(integrated_lufs(&z, 2, 48_000), None);
        assert_eq!(gain_to_target_db(&z, 2, 48_000, -16.0), None);
        assert_eq!(
            integrated_lufs(&sine(1000.0, -23.0, 0.2, 48_000, 2), 2, 48_000),
            None
        );
    }

    #[test]
    fn gain_reaches_target() {
        let s = sine(1000.0, -30.0, 5.0, 48_000, 1);
        let g = gain_to_target_db(&s, 1, 48_000, TARGET_LUFS).unwrap() as f32;
        let k = 10f32.powf(g / 20.0);
        let out: Vec<f32> = s.iter().map(|v| v * k).collect();
        let l = integrated_lufs(&out, 1, 48_000).unwrap();
        assert!((l - TARGET_LUFS).abs() < 0.05, "{l}");
    }

    #[test]
    fn tech_3341_case_4_both_gates() {
        // EBU Tech 3341 test 4: -72/-36/-23/-36/-72 dBFS for 10/10/60/10/10 s reads -23 LUFS.
        let mut v = Vec::new();
        for (db, secs) in [
            (-72.0, 10.0),
            (-36.0, 10.0),
            (-23.0, 60.0),
            (-36.0, 10.0),
            (-72.0, 10.0),
        ] {
            v.extend(sine(1000.0, db, secs, 48_000, 2));
        }
        let l = integrated_lufs(&v, 2, 48_000).unwrap();
        assert!((l + 23.0).abs() < 0.1, "{l}");
    }

    #[test]
    fn k_weighting_is_derived_for_each_rate() {
        // Away from 1 kHz the response must not depend on the rate (coefficients are computed
        // per rate, not copied from the 48 kHz tables).
        for hz in [100.0, 10_000.0] {
            let at = |rate| integrated_lufs(&sine(hz, -20.0, 5.0, rate, 2), 2, rate).unwrap();
            let r48 = at(48_000);
            for rate in [44_100, 96_000] {
                assert!(
                    (at(rate) - r48).abs() < 0.1,
                    "{hz} Hz at {rate}: {} vs {r48}",
                    at(rate)
                );
            }
        }
        // K-weighting is about +4.0 dB at 10 kHz and +0.7 dB at 1 kHz (where it cancels the
        // -0.691 offset), so 10 kHz reads about 3.3 dB above the same level at 1 kHz; the RLB
        // high-pass is about -1.1 dB at 100 Hz, so 100 Hz reads about 1.8 dB below.
        let hi = integrated_lufs(&sine(10_000.0, -20.0, 5.0, 48_000, 2), 2, 48_000).unwrap();
        let lo = integrated_lufs(&sine(100.0, -20.0, 5.0, 48_000, 2), 2, 48_000).unwrap();
        assert!((hi + 20.0 - 3.3).abs() < 0.3, "{hi}");
        assert!((lo + 20.0 + 1.8).abs() < 0.3, "{lo}");
    }
}
