// SPDX-License-Identifier: GPL-3.0-or-later
//! Onset bias: where an engine plays a transient relative to the output frame the chain
//! stamps with it (M2-05b3). The chain's stamps match each engine's own offline output to
//! 0.1 ms, but R3 plays the energy of a transient early at low speed, by up to 30 ms at
//! 20%. The count-in is placed against the audible onset: the first 1 ms window within
//! 10 dB of the transient's peak (`slowdown_testkit::audible_onsets`), not the -60 dB
//! pre-ringing that starts up to 16 ms earlier still.
//!
//! Tables hold (internal speed, bias in ms), measured on 50 impulses at varied phases
//! (median; spread p10-p90 about ±1.5 ms at 50%). A pitch shift by factor `p` runs the
//! engine at internal speed `speed / p` and resamples its output by `1 / p`: the bias is
//! `table(speed / p) / p` (checked within 0.5 ms at ±5 and ±12 semitones).

/// R3 finer. Points below 0.2 are measured at +12 semitones (speed 0.2-0.3), 4.0 at -12.
pub(crate) const R3_FINER: &[(f64, f64)] = &[
    (0.1, -82.3),
    (0.125, -61.0),
    (0.15, -47.9),
    (0.2, -29.7),
    (0.25, -20.2),
    (0.3, -15.0),
    (0.35, -11.3),
    (0.4, -9.0),
    (0.45, -7.4),
    (0.5, -5.8),
    (0.6, -4.1),
    (0.75, -1.9),
    (0.9, -0.8),
    (1.0, -0.4),
    (2.0, -0.6),
    (4.0, -2.2),
];

/// R3 short. Below about 40% it doubles transients; the bias is to the first of the two.
/// Points below 0.2 are measured at +12 semitones (speed 0.2 and 0.25), 4.0 at -12.
pub(crate) const R3_SHORT: &[(f64, f64)] = &[
    (0.1, -83.6),
    (0.125, -53.8),
    (0.2, -48.0),
    (0.25, -33.5),
    (0.3, -23.6),
    (0.35, -17.0),
    (0.4, -12.2),
    (0.45, -9.1),
    (0.5, -6.4),
    (0.6, -3.6),
    (0.75, -1.6),
    (0.9, -0.6),
    (1.0, -1.4),
    (1.25, -3.3),
    (1.5, -4.8),
    (1.75, -6.3),
    (2.0, -7.6),
    (4.0, -8.9),
];

/// Onset bias in output seconds (negative: early) from `table` at `speed` and `cents`,
/// interpolated linearly and held beyond its ends; 0 for an empty table. `rt-critical`:
/// no allocation, no panics (non-finite input gives 0).
pub fn onset_bias(table: &[(f64, f64)], speed: f64, cents: f64) -> f64 {
    let p = (cents / 1200.0).exp2();
    let x = speed / p;
    if !x.is_finite() || x <= 0.0 {
        return 0.0;
    }
    let i = table.partition_point(|&(s, _)| s < x);
    let ms = match (i.checked_sub(1).and_then(|j| table.get(j)), table.get(i)) {
        (Some(&(s0, b0)), Some(&(s1, b1))) => b0 + (b1 - b0) * (x - s0) / (s1 - s0),
        (Some(&(_, b)), None) | (None, Some(&(_, b))) => b,
        (None, None) => 0.0,
    };
    ms / 1000.0 / p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolates_holds_and_follows_pitch() {
        let t = &[(0.5, -6.0), (1.0, -2.0)];
        assert!((onset_bias(t, 0.75, 0.0) + 0.004).abs() < 1e-12);
        assert_eq!(onset_bias(t, 0.2, 0.0), -0.006);
        assert_eq!(onset_bias(t, 2.0, 0.0), -0.002);
        // +12 semitones: internal speed 0.5, output resampled by 1/2.
        assert!((onset_bias(t, 1.0, 1200.0) + 0.003).abs() < 1e-12);
        assert_eq!(onset_bias(&[], 1.0, 0.0), 0.0);
        assert_eq!(onset_bias(t, f64::NAN, 0.0), 0.0);
        assert_eq!(onset_bias(t, 1.0, f64::INFINITY), 0.0);
    }
}
