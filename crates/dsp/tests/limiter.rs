// SPDX-License-Identifier: GPL-3.0-or-later
//! The output limiter (M1-06b): SPEC-DSP-030 AC1–AC5 and SPEC-DSP-031. AC6 (export uses
//! the same limiter) holds by construction: render and live both run `Chain`, which ends
//! in this limiter; see `limiter_is_the_last_stage_of_the_chain` in `tests/chain.rs`.

use slowdown_dsp::limiter::{CEILING_DBFS, CLIP_INDICATOR_DB, HARD_CLAMP, Limiter};
use slowdown_testkit::assert_no_clicks;
use slowdown_testkit::rt::assert_no_alloc;
use slowdown_testkit::signal::{channel, interleave, log_chirp, sine};

const SR: u32 = 48_000;

fn ceiling() -> f32 {
    10f32.powf(CEILING_DBFS / 20.0)
}

/// Stereo: the same mono signal on both channels.
fn stereo(x: &[f32]) -> Vec<f32> {
    interleave(&[x, x])
}

/// Run `input` (interleaved stereo) through `lim` frame by frame.
fn run(lim: &mut Limiter, input: &[f32]) -> Vec<f32> {
    let mut out = input.to_vec();
    for frame in out.as_chunks_mut::<2>().0 {
        lim.process(frame);
    }
    out
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, v| m.max(v.abs()))
}

/// SPEC-DSP-030 AC1: a full-scale sine with +24 dB of gain (+12 dB EQ and +12 dB volume)
/// never exceeds −1 dBFS sample peak, and is limited smoothly, not clipped.
#[test]
fn ac1_ceiling_holds_at_plus_24_db() {
    let gain = 10f32.powf(24.0 / 20.0);
    let x: Vec<f32> = sine(SR, 2.0, 997.0, 1.0).iter().map(|v| v * gain).collect();
    let mut lim = Limiter::new(SR, 2);
    let out = run(&mut lim, &stereo(&x));
    assert!(peak(&out) <= ceiling(), "peak {}", peak(&out));
    assert!(
        peak(&out) > 0.98 * ceiling(),
        "the limiter should reach the ceiling"
    );
    // Clipping would leave corners at every peak; gain riding does not.
    assert_no_clicks(&channel(&out, 2, 0)[4800..], SR);
}

/// SPEC-DSP-030 AC2: a signal whose peaks stay below −1 dBFS passes unchanged after
/// latency alignment (residual far below −120 dBFS), with zero gain reduction.
#[test]
fn ac2_signal_below_ceiling_passes_unchanged() {
    let x = log_chirp(SR, 2.0, 50.0, 15_000.0, 0.99 * ceiling());
    let input = stereo(&x);
    let mut lim = Limiter::new(SR, 2);
    let out = run(&mut lim, &input);
    let d = lim.latency();
    assert_eq!(lim.take_gain_reduction_db(), 0.0);
    for (i, (o, x)) in out[2 * d..].iter().zip(&input).enumerate() {
        assert_eq!(o, x, "sample {i}");
    }
}

/// SPEC-DSP-030 AC3: look-ahead (the latency) is at most 5 ms at common rates, and the
/// release time constant lies in 50–200 ms.
#[test]
fn ac3_lookahead_and_release_times() {
    for sr in [44_100, 48_000, 96_000, 192_000] {
        let lat = Limiter::new(sr, 2).latency();
        assert!(
            lat >= 1 && lat as f64 <= 0.005 * f64::from(sr),
            "{sr} Hz: {lat}"
        );
    }
    // 200 ms at +12 dB over the ceiling, then a quiet tone: watch the gain recover.
    let loud = sine(SR, 0.2, 440.0, 4.0);
    let quiet = sine(SR, 2.0, 440.0, 0.1);
    let mut lim = Limiter::new(SR, 2);
    let _ = run(&mut lim, &stereo(&loud));
    let mut reduction = Vec::new();
    for &q in &quiet {
        let mut frame = [q, q];
        lim.process(&mut frame);
        let gr = lim.take_gain_reduction_db();
        reduction.push(1.0 - 10f32.powf(-gr / 20.0));
    }
    // Skip the look-ahead window, where the loud part is still in the delay line.
    let skip = 2 * lim.latency() + 2;
    let start = reduction[skip];
    assert!(start > 0.5, "expected ~13 dB of reduction, got {start}");
    let t = reduction[skip..]
        .iter()
        .position(|&r| r <= start / std::f32::consts::E)
        .expect("released");
    let tau_ms = t as f64 * 1000.0 / f64::from(SR);
    assert!((50.0..=200.0).contains(&tau_ms), "release τ = {tau_ms} ms");
    assert_eq!(*reduction.last().expect("frames"), 0.0, "fully released");
}

/// SPEC-DSP-030 AC4: gain reduction is reported, above the clip-indicator threshold for
/// a signal 12 dB over the ceiling, and 0 once nothing is reduced.
#[test]
fn ac4_gain_reduction_is_reported() {
    let mut lim = Limiter::new(SR, 2);
    let _ = run(&mut lim, &stereo(&sine(SR, 0.5, 440.0, 4.0)));
    let gr = lim.take_gain_reduction_db();
    assert!(gr > CLIP_INDICATOR_DB && gr < 14.0, "reported {gr} dB");
    let _ = run(&mut lim, &stereo(&sine(SR, 2.0, 440.0, 0.1)));
    let _ = lim.take_gain_reduction_db();
    let _ = run(&mut lim, &stereo(&sine(SR, 0.1, 440.0, 0.1)));
    assert_eq!(lim.take_gain_reduction_db(), 0.0);
}

/// SPEC-DSP-030 AC5 / SPEC-DSP-031: switched off, samples are hard-clamped to ±1.0 and
/// everything below passes unchanged.
#[test]
fn ac5_off_clamps_to_full_scale() {
    let x = sine(SR, 1.0, 440.0, 2.0);
    let input = stereo(&x);
    let mut lim = Limiter::new(SR, 2);
    lim.set_enabled(false);
    let out = run(&mut lim, &input);
    let d = lim.latency();
    assert_eq!(peak(&out), HARD_CLAMP);
    for (o, x) in out[2 * d..].iter().zip(&input) {
        assert_eq!(*o, x.clamp(-1.0, 1.0));
    }
    assert_eq!(lim.take_gain_reduction_db(), 0.0);
}

/// Review M1-06 #3: NaN and ±inf never reach the output or the gain-reduction report;
/// they are treated as silence and the signal around them is unharmed.
#[test]
fn non_finite_samples_become_silence() {
    let mut input = stereo(&sine(SR, 0.5, 440.0, 0.5));
    let bad = [
        (1000, f32::NAN),
        (1001, f32::INFINITY),
        (5000, f32::NEG_INFINITY),
    ];
    for (i, v) in bad {
        input[i] = v;
    }
    let mut lim = Limiter::new(SR, 2);
    let out = run(&mut lim, &input);
    assert!(out.iter().all(|x| x.is_finite()));
    assert_eq!(lim.take_gain_reduction_db(), 0.0);
    let d = lim.latency();
    for (i, v) in bad {
        assert_eq!(out[i + 2 * d], 0.0, "sample {i} ({v})");
    }
    assert_eq!(out[2 * d + 2], input[2]);
}

/// CLAUDE.md rule 3: `process` never allocates.
#[test]
fn process_does_not_allocate() {
    let input = stereo(&sine(SR, 1.0, 440.0, 4.0));
    let mut out = input.clone();
    let mut lim = Limiter::new(SR, 2);
    assert_no_alloc(|| {
        for frame in out.as_chunks_mut::<2>().0 {
            lim.process(frame);
        }
        lim.set_enabled(false);
        lim.take_gain_reduction_db()
    });
}
