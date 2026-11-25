// SPDX-License-Identifier: GPL-3.0-or-later
//! The graphic EQ (M4-02): SPEC-DSP-002, DSP-010, DSP-011, DSP-012 AC1/AC3/AC4.

use slowdown_dsp::eq::{BAND_HZ, BANDS, Eq, PRESETS, auto_preamp_db, nearest_band, preset};
use slowdown_testkit::assert_no_clicks;
use slowdown_testkit::rt::assert_no_alloc;
use slowdown_testkit::signal::{interleave, sine};

const RATES: [u32; 4] = [44_100, 48_000, 96_000, 192_000];

/// Steady-state gain in dB of `eq` (one channel) on a sine at `freq`, over whole periods
/// at the end of a signal long enough for any ramp and filter tail.
fn gain_db(eq: &mut Eq, sr: u32, freq: f64) -> f64 {
    let secs = (40.0 / freq).max(1.0);
    let x = sine(sr, secs, freq, 0.25);
    let mut y = x.clone();
    eq.process(&mut [&mut y[..]]);
    let periods = (secs / 2.0 * freq).floor();
    let n = (periods * f64::from(sr) / freq).round() as usize;
    let rms = |v: &[f32]| v.iter().map(|&s| f64::from(s).powi(2)).sum::<f64>();
    10.0 * (rms(&y[y.len() - n..]) / rms(&x[x.len() - n..])).log10()
}

fn eq_with(sr: u32, band: usize, db: f32) -> Eq {
    let mut eq = Eq::new(sr, 1);
    eq.set_band(band, db);
    eq
}

#[test]
fn layout_ranges_and_steps() {
    assert_eq!(
        BAND_HZ,
        [31.5, 63.0, 125.0, 250.0, 500.0, 1e3, 2e3, 4e3, 8e3, 16e3]
    );
    let mut eq = Eq::new(48_000, 2);
    assert_eq!(eq.bands(), [0.0; BANDS]);
    assert_eq!(eq.set_band(3, 3.3), 3.5);
    assert_eq!(eq.set_band(3, 20.0), 12.0);
    assert_eq!(eq.set_band(3, -20.0), -12.0);
    assert_eq!(eq.set_band(3, f32::NAN), -12.0);
    assert_eq!(eq.set_band(10, 3.0), 0.0);
    assert_eq!(eq.set_preamp(9.0), 6.0);
    assert_eq!(eq.set_preamp(-13.0), -12.0);
    assert_eq!(eq.set_preamp(-0.1), 0.0);
    assert!(eq.set_preamp(-0.1).is_sign_positive());
}

/// SPEC-DSP-010 AC5 at every supported rate.
#[test]
fn peaking_band_gain_at_centre_and_one_octave_away() {
    for sr in RATES {
        for (band, &f) in BAND_HZ.iter().enumerate().take(9).skip(1) {
            let centre = gain_db(&mut eq_with(sr, band, 6.0), sr, f);
            assert!(
                (centre - 6.0).abs() <= 0.5,
                "{sr} Hz, band {f}: {centre:.2} dB"
            );
            for g in [f / 2.0, f * 2.0] {
                let side = gain_db(&mut eq_with(sr, band, 6.0), sr, g);
                assert!(side < 3.0, "{sr} Hz, band {f}, at {g} Hz: {side:.2} dB");
            }
        }
    }
}

/// SPEC-DSP-010 AC6; the high shelf mirrored on a log scale (15 Hz ↔ 33.6 kHz, capped at
/// 0.45 × rate; 250 Hz ↔ 2016 Hz).
#[test]
fn shelves() {
    for sr in RATES {
        let lo15 = gain_db(&mut eq_with(sr, 0, 6.0), sr, 15.0);
        let lo250 = gain_db(&mut eq_with(sr, 0, 6.0), sr, 250.0);
        assert!(
            lo15 >= 5.0 && lo250 <= 0.5,
            "{sr}: {lo15:.2} / {lo250:.2} dB"
        );
        let top = (16_000.0_f64 * 31.5 / 15.0).min(0.45 * f64::from(sr));
        let hi_top = gain_db(&mut eq_with(sr, 9, 6.0), sr, top);
        let hi_low = gain_db(&mut eq_with(sr, 9, 6.0), sr, 2016.0);
        assert!(
            hi_top >= 5.0 && hi_low <= 0.5,
            "{sr}: {hi_top:.2} / {hi_low:.2} dB"
        );
    }
}

/// SPEC-DSP-010 AC4: the preamp scales the signal. That it comes before the bands is not
/// observable here: the filters are linear and run in f64, so the order changes nothing
/// measurable (it matters only for overload, and there is none in f64).
#[test]
fn preamp_applies() {
    let mut eq = Eq::new(48_000, 1);
    eq.set_preamp(-6.0);
    assert!((gain_db(&mut eq, 48_000, 1000.0) + 6.0).abs() < 0.01);
}

/// SPEC-DSP-010 AC7: a band above 0.45 × rate is off.
#[test]
fn bands_above_045_rate_are_off() {
    let eq = Eq::new(32_000, 1);
    assert!(!eq.band_enabled(9) && eq.band_enabled(8));
    assert!((0..BANDS).all(|b| Eq::new(44_100, 1).band_enabled(b)));
    let x = sine(32_000, 0.5, 14_000.0, 0.5);
    let mut y = x.clone();
    eq_with(32_000, 9, 12.0).process(&mut [&mut y[..]]);
    assert_eq!(x, y);
}

/// SPEC-DSP-011 AC1–AC3: bypass and all-zero are bit-exact skips; bypass keeps values.
#[test]
fn bypass_and_all_zero_are_exact() {
    let sr = 48_000;
    let x = sine(sr, 0.5, 440.0, 0.5);
    let run = |eq: &mut Eq| {
        let mut y = x.clone();
        eq.process(&mut [&mut y[..]]);
        y
    };
    let shape = [3.0, 6.0, 6.0, 3.0, -3.0, -6.0, -6.0, -6.0, -6.0, -6.0];
    let mut eq = Eq::new(sr, 1);
    assert_eq!(run(&mut eq), x, "flat at start");
    eq.set_bands(&shape);
    eq.set_preamp(-6.0);
    assert_ne!(run(&mut eq), x);
    eq.set_bypass(true);
    run(&mut eq); // ramp out and let the tails die
    assert_eq!(run(&mut eq), x, "bypassed");
    assert_eq!(eq.bands(), shape, "bypass keeps the values");
    eq.set_bypass(false);
    assert_ne!(run(&mut eq), x, "bypass off restores the EQ");
    eq.set_bands(&[0.0; BANDS]);
    eq.set_preamp(0.0);
    run(&mut eq);
    assert_eq!(run(&mut eq), x, "all zero");
}

/// A sine at `freq` through `eq`, in 64-frame blocks; `change(eq, t)` runs before each
/// block with `t` going 0 → 1 over 100 ms from 0.5 s. Asserts no clicks.
fn assert_change_is_smooth(sr: u32, freq: f64, mut eq: Eq, mut change: impl FnMut(&mut Eq, f32)) {
    let block = 64;
    let mut y = sine(sr, 1.0, freq, 0.2);
    let (start, sweep) = (sr as usize / 2, sr as usize / 10);
    for (i, chunk) in y.chunks_mut(block).enumerate() {
        let t = (i * block).saturating_sub(start).min(sweep) as f32 / sweep as f32;
        change(&mut eq, t);
        eq.process(&mut [chunk]);
    }
    assert_no_clicks(&y[sr as usize / 4..], sr);
}

/// SPEC-DSP-002 AC1: each band swept −12 → +12 dB in 100 ms on a sine at its centre,
/// and the low shelf at 192 kHz.
#[test]
fn band_sweep_has_no_clicks() {
    let sweep = |band| move |eq: &mut Eq, t: f32| _ = eq.set_band(band, -12.0 + 24.0 * t);
    for (band, &f) in BAND_HZ.iter().enumerate() {
        assert_change_is_smooth(48_000, f, eq_with(48_000, band, -12.0), sweep(band));
    }
    assert_change_is_smooth(192_000, 31.5, eq_with(192_000, 0, -12.0), sweep(0));
}

/// SPEC-DSP-002 AC1 for the preamp (−12 → +6 dB step) and for bypass toggles.
#[test]
fn preamp_step_and_bypass_toggle_have_no_clicks() {
    let mut eq = Eq::new(48_000, 1);
    eq.set_preamp(-12.0);
    assert_change_is_smooth(48_000, 1000.0, eq, |eq, t| {
        if t > 0.0 {
            eq.set_preamp(6.0);
        }
    });
    for f in [63.0, 1000.0] {
        let mut eq = Eq::new(48_000, 1);
        eq.set_bands(&[3.0, 6.0, 6.0, 3.0, -3.0, -6.0, -6.0, -6.0, -6.0, -6.0]);
        assert_change_is_smooth(48_000, f, eq, |eq, t| eq.set_bypass(t > 0.0 && t < 0.5));
    }
}

/// A non-finite sample resets that channel; the following samples are finite.
#[test]
fn non_finite_input_recovers() {
    let mut eq = eq_with(48_000, 4, 6.0);
    let mut x = sine(48_000, 0.1, 500.0, 0.5);
    x[100] = f32::NAN;
    eq.process(&mut [&mut x[..]]);
    assert!(x[100] == 0.0 && x[101..].iter().all(|s| s.is_finite()));
}

/// No channels: processing is a no-op, never a panic.
#[test]
fn zero_channels_is_a_no_op() {
    let mut eq = eq_with(48_000, 4, 6.0);
    eq.reset();
    let mut e = Eq::new(48_000, 0);
    e.set_band(4, 6.0);
    let mut buf = vec![0.5f32; 64];
    e.process_interleaved(&mut buf);
    e.process(&mut [&mut buf[..]]);
    assert_eq!(buf, vec![0.5; 64]);
}

/// SPEC-DSP-002 AC2: neither processing nor parameter changes allocate.
#[test]
fn process_and_changes_do_not_allocate() {
    let sr = 48_000;
    let mut x = interleave(&[&sine(sr, 0.5, 300.0, 0.5), &sine(sr, 0.5, 700.0, 0.5)]);
    let (mut l, mut r) = (sine(sr, 0.1, 100.0, 0.5), sine(sr, 0.1, 5e3, 0.5));
    let mut eq = Eq::new(sr, 2);
    assert_no_alloc(|| {
        eq.set_band(4, 6.0);
        eq.set_preamp(-3.0);
        eq.process_interleaved(&mut x);
        eq.set_bands(&[1.5; BANDS]);
        eq.apply_preset(&PRESETS[3]);
        eq.set_bypass(true);
        eq.process(&mut [&mut l[..], &mut r[..]]);
        eq.set_bypass(false);
        eq.process_interleaved(&mut x);
    });
}

/// Output depends on the frames, not on how they are split into calls.
#[test]
fn block_size_independent() {
    let sr = 44_100;
    let x = sine(sr, 0.3, 220.0, 0.5);
    let run = |block: usize| {
        let mut eq = Eq::new(sr, 1);
        let mut y = x.clone();
        let mut done = 0;
        for chunk in y.chunks_mut(block) {
            if done <= 3000 && done + chunk.len() > 3000 {
                // Same frame for every block size: split here.
                let (a, b) = chunk.split_at_mut(3000 - done);
                eq.process(&mut [a]);
                eq.set_band(2, 9.0);
                eq.set_preamp(-4.5);
                eq.process(&mut [b]);
            } else {
                eq.process(&mut [chunk]);
            }
            done += chunk.len();
        }
        y
    };
    let one = run(1);
    assert_eq!(one, run(37));
    assert_eq!(one, run(512));
}

/// Stability: random gains every block, full-scale input — always finite and bounded.
#[test]
fn random_gains_stay_stable() {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    for sr in RATES {
        let mut eq = Eq::new(sr, 2);
        let mut buf = vec![0.0f32; 2 * 256];
        for _ in 0..400 {
            for _ in 0..3 {
                let band = (rnd() * BANDS as f64) as usize;
                eq.set_band(band, (rnd() * 24.0 - 12.0) as f32);
            }
            eq.set_preamp((rnd() * 18.0 - 12.0) as f32);
            if rnd() < 0.05 {
                eq.set_bypass(rnd() < 0.5);
            }
            let n = 1 + (rnd() * 255.0) as usize;
            for s in &mut buf[..2 * n] {
                *s = if rnd() < 0.5 { 1.0 } else { -1.0 } * rnd() as f32;
            }
            eq.process_interleaved(&mut buf[..2 * n]);
            assert!(buf[..2 * n].iter().all(|s| s.is_finite() && s.abs() < 32.0));
        }
    }
}

/// SPEC-DSP-012 AC1, AC3 and AC4.
#[test]
fn presets_auto_preamp_and_nearest_band() {
    let keys: Vec<_> = PRESETS.iter().map(|p| p.key).collect();
    assert_eq!(
        keys,
        [
            "flat",
            "bass-boost",
            "bass-cut",
            "guitar-presence",
            "vocal-cut",
            "bass-focus"
        ]
    );
    let bc = preset("Bass-Cut").expect("case-insensitive");
    assert_eq!(
        bc.bands,
        [-12.0, -12.0, -9.0, -6.0, -2.0, 0.0, 0.0, 0.0, 0.0, 0.0]
    );
    assert_eq!(preset("bass-focus").expect("preset").preamp_db, -6.0);
    assert!(preset("loud").is_none());
    assert_eq!(auto_preamp_db(&PRESETS[5].bands), -3.0);
    assert_eq!(auto_preamp_db(&PRESETS[2].bands), 0.0);
    assert_eq!(auto_preamp_db(&[12.0; BANDS]), -6.0);
    let mut b = [0.0; BANDS];
    b[4] = 5.5;
    assert_eq!(auto_preamp_db(&b), -3.0, "-2.75 rounds to the next step");
    let n = |f| nearest_band(f).expect("band");
    assert_eq!(
        [n(60.0), n(1000.0), n(10.0), n(20_000.0), n(90.0)],
        [1, 5, 0, 9, 2]
    );
    assert_eq!(nearest_band(0.0), None);
    assert_eq!(nearest_band(f64::NAN), None);
}
