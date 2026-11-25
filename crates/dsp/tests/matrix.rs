// SPDX-License-Identifier: GPL-3.0-or-later
//! The channel matrix (M4-03): SPEC-PLAY-051 (balance), SPEC-PLAY-052 (channel modes),
//! SPEC-PLAY-042 (mono processing) and SPEC-DSP-002 AC2 (no allocation on changes).

use slowdown_dsp::matrix::{ChannelMode, MATRIX_RAMP_MS, Matrix, target_matrix};
use slowdown_testkit::assert_no_clicks;
use slowdown_testkit::measure::rms_dbfs;
use slowdown_testkit::rt::assert_no_alloc;
use slowdown_testkit::signal::{channel, interleave, sine};

const SR: u32 = 48_000;
const MODES: [ChannelMode; 6] = [
    ChannelMode::Stereo,
    ChannelMode::Left,
    ChannelMode::Right,
    ChannelMode::Mono,
    ChannelMode::Swap,
    ChannelMode::Invert,
];

fn ramp_frames() -> usize {
    (MATRIX_RAMP_MS * f64::from(SR) / 1000.0).round() as usize
}

/// Distinct test signals: 440 Hz in L, 660 Hz in R.
fn test_stereo(secs: f64) -> (Vec<f32>, Vec<f32>) {
    (sine(SR, secs, 440.0, 0.5), sine(SR, secs, 660.0, 0.3))
}

fn run(m: &mut Matrix, l: &[f32], r: &[f32]) -> (Vec<f32>, Vec<f32>) {
    let mut buf = interleave(&[l, r]);
    m.process(&mut buf);
    (channel(&buf, 2, 0), channel(&buf, 2, 1))
}

/// A matrix already settled on `mode` and `balance`.
fn settled(mode: ChannelMode, balance: f32) -> Matrix {
    let mut m = Matrix::new(SR, 2);
    m.set_mode(mode);
    m.set_balance(balance);
    let mut warm = vec![0.0; 2 * 2 * ramp_frames()];
    m.process(&mut warm);
    m
}

fn assert_matrix(got: [[f32; 2]; 2], want: [[f32; 2]; 2], what: &str) {
    for (g, w) in got.iter().flatten().zip(want.iter().flatten()) {
        assert!((g - w).abs() < 1e-6, "{what}: {got:?} != {want:?}");
    }
}

/// SPEC-PLAY-052: the matrix of each mode, `[Lout;Rout] = M·[L;R]`.
#[test]
fn mode_matrices_match_the_spec() {
    let want = [
        [[1.0, 0.0], [0.0, 1.0]],
        [[1.0, 0.0], [1.0, 0.0]],
        [[0.0, 1.0], [0.0, 1.0]],
        [[0.5, 0.5], [0.5, 0.5]],
        [[0.0, 1.0], [1.0, 0.0]],
        [[1.0, 0.0], [0.0, -1.0]],
    ];
    for (mode, w) in MODES.into_iter().zip(want) {
        assert_matrix(target_matrix(mode, 0.0, false), w, &format!("{mode:?}"));
    }
}

/// SPEC-PLAY-052 AC1: each mode matches its matrix within 0.01 dB on test signals.
#[test]
fn ac1_each_mode_matches_its_matrix_within_001_db() {
    let (l, r) = test_stereo(0.5);
    for mode in MODES {
        let mut m = settled(mode, 0.0);
        let (lo, ro) = run(&mut m, &l, &r);
        let mx = target_matrix(mode, 0.0, false);
        let want = |row: [f32; 2]| -> Vec<f32> {
            l.iter()
                .zip(&r)
                .map(|(a, b)| row[0] * a + row[1] * b)
                .collect()
        };
        for (got, w) in [(lo, want(mx[0])), (ro, want(mx[1]))] {
            let err: Vec<f32> = got.iter().zip(&w).map(|(g, w)| g - w).collect();
            assert!(rms_dbfs(&err) < -120.0, "{mode:?}: residual");
            let diff = (rms_dbfs(&got) - rms_dbfs(&w)).abs();
            assert!(diff < 0.01, "{mode:?}: level off by {diff} dB");
        }
    }
}

/// SPEC-PLAY-051 AC1: `(1−|b|/100)·I + (|b|/100)·M_side`.
#[test]
fn balance_follows_the_ac1_formula() {
    for b in [-100.0f32, -60.0, -25.0, 0.0, 10.0, 75.0, 100.0] {
        let a = b.abs() / 100.0;
        let side = if b < 0.0 { 0 } else { 1 };
        let mut want = [[1.0 - a, 0.0], [0.0, 1.0 - a]];
        want[0][side] += a;
        want[1][side] += a;
        assert_matrix(
            target_matrix(ChannelMode::Stereo, b, false),
            want,
            &format!("b={b}"),
        );
    }
}

/// SPEC-PLAY-051 AC2: b = −100 on a sine only in R gives silence (< −90 dBFS), also when
/// reached by a ramp from 0.
#[test]
fn ac2_balance_left_silences_a_right_only_sine() {
    let r = sine(SR, 0.5, 1000.0, 1.0);
    let l = vec![0.0; r.len()];
    let mut m = Matrix::new(SR, 2);
    m.set_balance(-100.0);
    let (lo, ro) = run(&mut m, &l, &r);
    let n = ramp_frames();
    assert!(rms_dbfs(&lo[n..]) < -90.0 && rms_dbfs(&ro[n..]) < -90.0);
}

/// SPEC-PLAY-052 AC2 and SPEC-DSP-002: changes crossfade over about 10 ms, without a
/// click, from every mode to every other.
#[test]
fn ac2_mode_and_balance_changes_ramp_without_clicks() {
    let (l, r) = test_stereo(4.0);
    let step = SR as usize / 10;
    let mut m = Matrix::new(SR, 2);
    let mut buf = interleave(&[&l, &r]);
    for (k, chunk) in buf.chunks_mut(2 * step).enumerate() {
        match k % 8 {
            6 => m.set_balance(-70.0),
            7 => m.set_balance(40.0),
            i => {
                m.set_balance(0.0);
                m.set_mode(MODES[(k * 5 + i) % MODES.len()]);
            }
        }
        m.process(chunk);
    }
    assert_no_clicks(&channel(&buf, 2, 0), SR);
    assert_no_clicks(&channel(&buf, 2, 1), SR);
}

/// The ramp is about 10 ms: half way through it the value is between, after it settled.
#[test]
fn ramp_takes_about_10_ms() {
    let n = ramp_frames();
    let (l, _) = test_stereo(0.1);
    let silent = vec![0.0; l.len()];
    let mut m = Matrix::new(SR, 2);
    m.set_mode(ChannelMode::Left);
    let (_, ro) = run(&mut m, &l, &silent);
    let ratio = |i: usize| ro[i] / l[i];
    let mid = (n / 2..n)
        .find(|&i| l[i].abs() > 0.1)
        .expect("a loud sample mid-ramp");
    assert!(
        ratio(mid) > 0.05 && ratio(mid) < 0.95,
        "mid-ramp gain {}",
        ratio(mid)
    );
    assert!(
        ro[n..].iter().zip(&l[n..]).all(|(a, b)| a == b),
        "settled after 10 ms"
    );
}

/// SPEC-DSP-002 AC2: no allocation when processing or changing parameters.
#[test]
fn process_and_changes_do_not_allocate() {
    let (l, r) = test_stereo(0.2);
    let mut buf = interleave(&[&l, &r]);
    let mut m = Matrix::new(SR, 2);
    assert_no_alloc(|| {
        for (i, chunk) in buf.chunks_mut(256).enumerate() {
            m.set_mode(MODES[i % MODES.len()]);
            m.set_balance(i as f32 * 7.0 - 100.0);
            m.set_mono_processing(i % 3 == 0);
            m.process(chunk);
            let _ = m.mono_source();
        }
    });
}

/// Mono input passes through unchanged whatever the settings; stereo at identity is
/// bit-exact.
#[test]
fn mono_input_and_identity_pass_bit_exact() {
    let (l, r) = test_stereo(0.1);
    let mut m = Matrix::new(SR, 1);
    m.set_mode(ChannelMode::Invert);
    m.set_balance(55.0);
    m.set_mono_processing(true);
    let mut buf = l.clone();
    m.process(&mut buf);
    assert_eq!(buf, l);
    assert!(m.mono_source());

    let mut m = Matrix::new(SR, 2);
    let (lo, ro) = run(&mut m, &l, &r);
    assert_eq!((lo, ro), (l, r));
}

/// SPEC-PLAY-052 AC3 and SPEC-PLAY-042: one channel is enough for the stretcher when
/// both ears get the same signal.
#[test]
fn mono_source_when_both_ears_get_the_same() {
    let cases = [
        (ChannelMode::Stereo, 0.0, false, false),
        (ChannelMode::Swap, 0.0, false, false),
        (ChannelMode::Invert, 0.0, false, false),
        (ChannelMode::Stereo, 50.0, false, false),
        (ChannelMode::Left, 0.0, false, true),
        (ChannelMode::Right, 30.0, false, true),
        (ChannelMode::Mono, 0.0, false, true),
        (ChannelMode::Stereo, -100.0, false, true),
        (ChannelMode::Swap, 100.0, false, true),
        (ChannelMode::Stereo, 0.0, true, true),
        (ChannelMode::Invert, -20.0, true, true),
    ];
    for (mode, b, mono, want) in cases {
        let mut m = Matrix::new(SR, 2);
        m.set_mode(mode);
        m.set_balance(b);
        m.set_mono_processing(mono);
        assert_eq!(m.mono_source(), want, "{mode:?} b={b} mono={mono}");
    }
}

/// SPEC-PLAY-042: mono processing sends the mono mix (L+R)/2 of what would be heard to
/// both ears.
#[test]
fn mono_processing_sums_to_both_ears() {
    assert_matrix(
        target_matrix(ChannelMode::Stereo, 0.0, true),
        [[0.5, 0.5], [0.5, 0.5]],
        "stereo",
    );
    assert_matrix(
        target_matrix(ChannelMode::Left, 0.0, true),
        [[1.0, 0.0], [1.0, 0.0]],
        "left keeps L",
    );
    let (l, r) = test_stereo(0.2);
    let mut m = Matrix::new(SR, 2);
    m.set_mono_processing(true);
    let mut warm = vec![0.0; 4 * ramp_frames()];
    m.process(&mut warm);
    let (lo, ro) = run(&mut m, &l, &r);
    assert_eq!(lo, ro);
    assert!((lo[100] - 0.5 * (l[100] + r[100])).abs() < 1e-6);
}

/// Balance is clamped to ±100; NaN is ignored.
#[test]
fn balance_is_clamped_and_nan_ignored() {
    let mut m = Matrix::new(SR, 2);
    m.set_balance(-250.0);
    assert_eq!(m.balance(), -100.0);
    m.set_balance(f32::NAN);
    assert_eq!(m.balance(), -100.0);
    m.set_mode(ChannelMode::Swap);
    assert_eq!(m.mode(), ChannelMode::Swap);
}

/// Retargets every 2 ms, mid-ramp, still give no click.
#[test]
fn mid_ramp_retargets_do_not_click() {
    let (l, r) = test_stereo(1.0);
    let mut m = Matrix::new(SR, 2);
    let mut buf = interleave(&[&l, &r]);
    let step = 2 * SR as usize / 500;
    for (k, chunk) in buf.chunks_mut(step).enumerate() {
        m.set_mode(MODES[(k * 5) % MODES.len()]);
        m.process(chunk);
    }
    assert_no_clicks(&channel(&buf, 2, 0), SR);
    assert_no_clicks(&channel(&buf, 2, 1), SR);
}

/// Block-size independence: 1-frame chunks equal one block, bit for bit.
#[test]
fn one_frame_chunks_equal_one_block() {
    let (l, r) = test_stereo(0.1);
    let run_with = |frames: usize| {
        let mut m = Matrix::new(SR, 2);
        let mut buf = interleave(&[&l, &r]);
        m.set_mode(ChannelMode::Swap);
        let (head, tail) = buf.split_at_mut(2 * 200);
        for c in head.chunks_mut(2 * frames) {
            m.process(c);
        }
        m.set_balance(-40.0);
        for c in tail.chunks_mut(2 * frames) {
            m.process(c);
        }
        buf
    };
    assert_eq!(run_with(1), run_with(1 << 20));
}

/// The ramp settles after exactly round(0.01 · sr) frames at other rates too.
#[test]
fn ramp_length_follows_the_sample_rate() {
    for sr in [44_100u32, 96_000] {
        let n = (0.01 * f64::from(sr)).round() as usize;
        let mut m = Matrix::new(sr, 2);
        m.set_mode(ChannelMode::Left);
        let mut buf = vec![0.0; 2 * (n - 1)];
        m.process(&mut buf);
        assert!(m.is_ramping() && !m.mono_now(), "{sr}: settled too early");
        m.process(&mut [0.0; 2]);
        assert!(
            !m.is_ramping() && m.mono_now(),
            "{sr}: not settled after {n}"
        );
    }
}

/// `mono_now` waits for the ramp; `mono_source` describes the target at once.
#[test]
fn mono_now_waits_for_the_ramp() {
    let mut m = Matrix::new(SR, 2);
    m.set_mode(ChannelMode::Right);
    assert!(m.mono_source() && !m.mono_now());
    m.process(&mut vec![0.0; 2 * ramp_frames()]);
    assert!(m.mono_now());
}

/// More than two channels ignore mode and balance; an odd-length buffer does not panic.
#[test]
fn many_channels_pass_through_and_odd_lengths_are_safe() {
    let x: Vec<f32> = (0..600).map(|i| (i as f32 * 0.01).sin()).collect();
    let mut m = Matrix::new(SR, 3);
    m.set_mode(ChannelMode::Swap);
    m.set_balance(-100.0);
    let mut buf = x.clone();
    m.process(&mut buf);
    assert_eq!(buf, x);
    assert!(!m.mono_source());

    let mut m = Matrix::new(SR, 2);
    m.set_mode(ChannelMode::Swap);
    let mut odd = x[..7].to_vec();
    m.process(&mut odd);
    assert_eq!(odd[6], x[6], "the trailing half frame is left alone");
}

/// SPEC-PLAY-042: mono processing with `Invert` sums (L+R)/2, like the other modes.
#[test]
fn mono_processing_with_invert_sums() {
    assert_matrix(
        target_matrix(ChannelMode::Invert, 0.0, true),
        [[0.5, 0.5], [0.5, 0.5]],
        "invert + mono",
    );
}
