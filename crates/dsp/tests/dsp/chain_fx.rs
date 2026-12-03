// SPDX-License-Identifier: GPL-3.0-or-later
//! `dsp::Chain` effects (M4-05): the channel matrix before the stretcher with a
//! one-channel engine path, the EQ after it, volume to +12 dB and the limiter meter
//! (SPEC-DSP-001, DSP-002, DSP-030, PLAY-021, PLAY-050, PLAY-052, EXP-001).

use crate::chain_util;

use chain_util::{BLOCK, Fifo, SR, VecSource, cfg, render, run_to, tone, warmed};
use lento_dsp::chain::{Chain, MAX_VOLUME_DB};
use lento_dsp::eq::{Eq, PRESETS, preset};
use lento_dsp::limiter::CEILING_DBFS;
use lento_dsp::matrix::ChannelMode;
use lento_dsp::stretch::{
    Latency, RubberBand, RubberBandEngine, StretchConfig, StretchError, Stretcher, warm_up,
};
use lento_testkit::measure::{pitch_hz, rms_dbfs};
use lento_testkit::rt::{assert_no_alloc, permit_alloc};
use lento_testkit::signal::{channel, interleave, sine, stereo_pattern};
use lento_testkit::{assert_no_clicks, null_test};
use lento_types::{Pitch, Speed};
use std::time::Instant;

fn speed(pct: f64) -> Speed {
    Speed::from_percent(pct).value
}

fn pitch(cents: i32) -> Pitch {
    Pitch::from_cents(cents).value
}

/// A warmed real-time engine with `channels` channels.
fn engine(e: RubberBandEngine, channels: usize) -> RubberBand {
    let mut s = RubberBand::new(StretchConfig { channels, ..cfg() }, e).expect("instance");
    warm_up(&mut s);
    s
}

fn stereo(l: &[f32], r: &[f32]) -> Vec<f32> {
    interleave(&[l, r])
}

fn ch(x: &[f32], c: usize, range: std::ops::Range<usize>) -> Vec<f32> {
    channel(x, 2, c)[range].to_vec()
}

/// Level in dB of the `freq` component of `x` (Hann-windowed Goertzel).
fn tone_db(x: &[f32], freq: f64) -> f64 {
    let n = x.len() as f64;
    let w = 2.0 * std::f64::consts::PI * freq / f64::from(SR);
    let (mut s1, mut s2) = (0.0f64, 0.0f64);
    for (i, &v) in x.iter().enumerate() {
        let hann = 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / n).cos();
        let s0 = f64::from(v) * hann + 2.0 * w.cos() * s1 - s2;
        (s2, s1) = (s1, s0);
    }
    let p = s1 * s1 + s2 * s2 - 2.0 * w.cos() * s1 * s2;
    10.0 * (p.max(1e-30) / (n * n)).log10()
}

/// How far the 660 Hz (R) tone lies above the 440 Hz (L) tone in `x`, in dB, from the
/// power summed over 4096-frame windows (short enough for a stretcher's tiny pitch drift).
fn r_over_l(x: &[f32]) -> f64 {
    let power = |f: f64| -> f64 {
        x.as_chunks::<4096>()
            .0
            .iter()
            .map(|w| 10f64.powf(tone_db(w, f) / 10.0))
            .sum()
    };
    10.0 * (power(660.0) / power(440.0)).log10()
}

/// A stretcher that counts the samples (frames × channels) fed to it.
struct Counting<S> {
    s: S,
    fed: usize,
}

impl<S: Stretcher> Stretcher for Counting<S> {
    fn config(&self) -> StretchConfig {
        self.s.config()
    }
    fn configure(&mut self, cfg: StretchConfig) -> Result<(), StretchError> {
        self.s.configure(cfg)
    }
    fn live_changes_rt_safe(&self) -> bool {
        self.s.live_changes_rt_safe()
    }
    fn set_speed(&mut self, speed: f64) -> f64 {
        self.s.set_speed(speed)
    }
    fn set_pitch_cents(&mut self, cents: f64) -> f64 {
        self.s.set_pitch_cents(cents)
    }
    fn speed(&self) -> f64 {
        self.s.speed()
    }
    fn pitch_cents(&self) -> f64 {
        self.s.pitch_cents()
    }
    fn onset_bias(&self) -> f64 {
        self.s.onset_bias()
    }
    fn latency(&self) -> Latency {
        self.s.latency()
    }
    fn samples_required(&self) -> usize {
        self.s.samples_required()
    }
    fn process(&mut self, input: &[&[f32]], last: bool) -> usize {
        self.fed += input.iter().map(|c| c.len()).sum::<usize>();
        self.s.process(input, last)
    }
    fn available(&self) -> Option<usize> {
        self.s.available()
    }
    fn retrieve(&mut self, output: &mut [&mut [f32]]) -> usize {
        self.s.retrieve(output)
    }
    fn reset(&mut self) {
        self.s.reset();
    }
}

/// SPEC-DSP-001 AC1: with pitch +3 st, a +12 dB boost at 1 kHz boosts the 1 kHz *output*
/// tone (from an 841 Hz input) by the EQ's 1 kHz gain, not by its gain at 841 Hz.
#[test]
fn spec_dsp_001_ac1_eq_follows_the_pitch_shift() {
    let f_in = 1000.0 / 2f64.powf(0.25);
    let x = sine(SR, 2.0, f_in, 0.1);
    let run = |boost: bool| {
        let mut c = Chain::new(
            VecSource::new(stereo(&x, &x)),
            warmed(RubberBandEngine::R3Finer),
        );
        c.set_pitch(pitch(300));
        if boost {
            assert_eq!(c.set_eq_band(5, 12.0), 12.0);
        }
        let out = render(&mut c, 512, 96_000, |_, _| {});
        rms_dbfs(&ch(&out, 0, 48_000..90_000))
    };
    let gain = run(true) - run(false);
    let eq_gain = |f: f64| {
        let mut eq = Eq::new(SR, 1);
        eq.set_band(5, 12.0);
        let dry = sine(SR, 1.0, f, 0.1);
        let mut y = dry.clone();
        eq.process(&mut [y.as_mut_slice()]);
        rms_dbfs(&y[24_000..]) - rms_dbfs(&dry[24_000..])
    };
    let (at_out, at_in) = (eq_gain(1000.0), eq_gain(f_in));
    eprintln!("boost {gain:.2} dB; EQ at 1 kHz {at_out:.2}, at {f_in:.0} Hz {at_in:.2}");
    assert!((gain - at_out).abs() < 0.5, "{gain:.2} vs {at_out:.2}");
    assert!(gain > at_in + 1.0, "{gain:.2} vs pre-stretch {at_in:.2}");
}

/// SPEC-DSP-001 AC2: in `best` quality, an EQ change and a volume change are heard within
/// 50 ms (they come after the stretcher).
#[test]
fn spec_dsp_001_ac2_eq_and_volume_are_heard_within_50_ms() {
    let x = sine(SR, 4.0, 1000.0, 0.1);
    let mut c = Chain::new(
        VecSource::new(stereo(&x, &x)),
        warmed(RubberBandEngine::R3Finer),
    );
    c.set_speed(speed(70.0));
    let (f, g) = (48_000, 72_000);
    let mut out = render(&mut c, 512, f, |_, _| {});
    c.set_eq_band(5, 12.0);
    run_to(&mut c, &mut out, 512, g, |_, _| {});
    c.set_volume_db(-20.0);
    run_to(&mut c, &mut out, 512, g + 4800, |_, _| {});
    let level = |r: std::ops::Range<usize>| rms_dbfs(&ch(&out, 0, r));
    let (before, after) = (level(f - 2400..f), level(f + 1440..f + 2400));
    assert!(after > before + 11.0, "EQ: {before:.1} -> {after:.1} dB");
    let (before, after) = (level(g - 2400..g), level(g + 1440..g + 2400));
    assert!(
        after < before - 19.0,
        "volume: {before:.1} -> {after:.1} dB"
    );
}

/// SPEC-DSP-030 AC1/AC4, SPEC-PLAY-050 AC1: a full-scale sine with +12 dB EQ and +12 dB
/// volume never exceeds −1 dBFS, and the meter lights the clip indicator; a quiet signal
/// shows no gain reduction. Volume is clamped to +12 dB.
#[test]
fn spec_dsp_030_ac1_full_scale_with_eq_and_volume_stays_below_the_ceiling() {
    for (amp, loud) in [(1.0, true), (0.1, false)] {
        let x = sine(SR, 1.0, 1000.0, amp);
        let mut c = Chain::new(VecSource::new(stereo(&x, &x)), Fifo::new(true));
        if loud {
            c.set_eq_bands(&[12.0; 10]);
            c.set_eq_preamp(6.0);
            c.set_volume_db(20.0);
            assert_eq!(c.volume_db(), MAX_VOLUME_DB);
        }
        let (mut peak, mut clipped, mut gr) = (0.0f32, false, 0.0f32);
        let mut buf = vec![0.0f32; 2 * 480];
        loop {
            let r = c.process(&mut buf);
            peak = buf[..2 * r.frames].iter().fold(peak, |m, v| m.max(v.abs()));
            (clipped, gr) = (clipped || c.clipping(), gr.max(c.gain_reduction_db()));
            if r.ended {
                break;
            }
        }
        assert!(peak <= 10f32.powf(CEILING_DBFS / 20.0), "peak {peak}");
        assert_eq!(clipped, loud, "clip light, gain reduction {gr} dB");
        assert_eq!(gr > 0.0, loud, "gain reduction {gr} dB");
    }
}

/// SPEC-PLAY-021 AC1 with effects: after EQ, matrix, balance and volume return to neutral
/// at 100 %, the output nulls against the input below −90 dBFS again.
#[test]
fn effects_back_at_neutral_null_against_the_input() {
    let input = stereo_pattern(SR, 3.0);
    let mut c = Chain::new(
        VecSource::new(input.clone()),
        warmed(RubberBandEngine::R3Finer),
    );
    c.set_eq_band(3, 6.0);
    c.set_eq_preamp(-3.0);
    c.set_channel_mode(ChannelMode::Left);
    c.set_balance(40.0);
    c.set_volume_db(6.0);
    let mut out = render(&mut c, 512, 24_000, |_, _| {});
    c.set_eq_band(3, 0.0);
    c.set_eq_preamp(0.0);
    c.set_channel_mode(ChannelMode::Stereo);
    c.set_balance(0.0);
    c.set_volume_db(0.0);
    run_to(&mut c, &mut out, 512, usize::MAX, |_, _| {});
    let d = c.latency_frames();
    for k in 0..2 {
        let (i, o) = (channel(&input, 2, k), channel(&out, 2, k));
        let n = null_test(&i[..20_000], &o[..20_000 + d], 512).expect("null");
        assert!(n.residual_dbfs > -40.0, "ch {k}: the effects acted: {n:?}");
        let tail = &i[i.len() - 48_000..];
        let n = null_test(tail, &o[o.len() - 48_000 - d..], 512).expect("null");
        assert_eq!(n.lag, d as isize);
        assert!(n.residual_dbfs < -90.0, "ch {k} tail: {n:?}");
    }
}

/// SPEC-EXP-001 AC1 at the chain level (the render-vs-capture test is M4-09): with mono
/// processing (one-channel engine), an EQ preset, speed and EQ/volume changes at the same
/// output frames, live-sized and render-sized blocks give the same output. Mono
/// processing is switched on before the first frame (as a render does) and, in a second
/// case, mid-stream from stereo.
#[test]
fn spec_exp_001_ac1_eq_and_mono_render_matches_live() {
    let input = stereo_pattern(SR, 4.0);
    let run = |block: usize, switch_at: usize| {
        let mut c = Chain::new(
            VecSource::new(input.clone()),
            warmed(RubberBandEngine::R3Finer),
        );
        c.set_speed(speed(80.0));
        c.apply_eq_preset(preset("bass-boost").expect("preset"));
        let mut out = Vec::new();
        for at in [switch_at, 30_000, 60_000] {
            run_to(&mut c, &mut out, block, at, |_, _| {});
            match at {
                30_000 => _ = c.set_eq_band(7, -6.0),
                60_000 => c.set_volume_db(-3.0),
                _ => {
                    c.set_mono_processing(true);
                    assert_eq!(c.stretch_channels_pending(), Some(1));
                    let s = engine(RubberBandEngine::R3Finer, 1);
                    assert!(c.swap_stretcher(s).is_ok());
                    assert_eq!(c.stretch_channels_pending(), None);
                }
            }
        }
        run_to(&mut c, &mut out, block, usize::MAX, |_, _| {});
        assert_eq!(c.stretcher().config().channels, 1);
        while c.take_retired().is_some() {}
        out
    };
    for switch_at in [0, 20_000] {
        let live = run(256, switch_at);
        let rendered = run(4096, switch_at);
        assert_eq!(live.len(), rendered.len());
        let worst = live
            .iter()
            .zip(&rendered)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            worst <= 1e-3,
            "switch at {switch_at}: residual {worst} (> -60 dBFS)"
        );
        let tail = &live[2 * 96_000..2 * 140_000];
        // Bit-equal ears from the start; after a mid-stream switch the EQ's two channel
        // states (different before) converge to within rounding.
        let tol = if switch_at == 0 { 0.0 } else { 1e-6 };
        let worst = tail
            .chunks(2)
            .map(|f| (f[0] - f[1]).abs())
            .fold(0.0f32, f32::max);
        assert!(
            worst <= tol,
            "switch at {switch_at}: ears differ by {worst}"
        );
        // The mono mix holds L's 440 Hz and R's 660 Hz tones at equal level.
        let d = r_over_l(&channel(tail, 2, 0));
        assert!(d.abs() < 2.0, "switch at {switch_at}: R vs L {d:.1} dB");
    }
}

/// SPEC-PLAY-052 AC3: `left`, `right` and `mono` run a one-channel engine: half the
/// samples go through the stretcher, and both ears get the same signal at the level
/// a stereo engine gives. Wall time is printed, not asserted (shared CI machines).
#[test]
fn spec_play_052_ac3_mono_modes_stretch_one_channel() {
    let l = sine(SR, 3.0, 440.0, 0.3);
    let r = sine(SR, 3.0, 660.0, 0.2);
    let input = stereo(&l, &r);
    let run = |mode: ChannelMode, mono: bool| {
        let s = Counting {
            s: warmed(RubberBandEngine::R3Finer),
            fed: 0,
        };
        let mut c = Chain::new(VecSource::new(input.clone()), s);
        c.set_speed(speed(80.0));
        c.set_channel_mode(mode);
        if mono {
            let s = Counting {
                s: engine(RubberBandEngine::R3Finer, 1),
                fed: 0,
            };
            assert!(c.swap_stretcher(s).is_ok());
        }
        let t = Instant::now();
        let out = render(&mut c, BLOCK, 96_000, |_, _| {});
        (out, c.stretcher().fed, t.elapsed())
    };
    for mode in [ChannelMode::Left, ChannelMode::Right, ChannelMode::Mono] {
        let (two, fed2, t2) = run(mode, false);
        let (one, fed1, t1) = run(mode, true);
        eprintln!("{mode:?}: stereo engine {t2:?}, one channel {t1:?}");
        let ratio = fed1 as f64 / fed2 as f64;
        assert!((0.45..0.55).contains(&ratio), "{mode:?}: fed ratio {ratio}");
        assert!(one.chunks(2).all(|f| f[0] == f[1]), "{mode:?}: equal ears");
        // The content matches the mode: L is 440 Hz at 0.3, R 660 Hz at 0.2.
        let d = r_over_l(&ch(&one, 0, 24_000..96_000));
        let want = match mode {
            ChannelMode::Left => d < -40.0,
            ChannelMode::Right => d > 40.0,
            _ => (d - 20.0 * (0.2f64 / 0.3).log10()).abs() < 1.0,
        };
        assert!(want, "{mode:?}: R vs L {d:.1} dB");
        let (a, b) = (
            rms_dbfs(&ch(&one, 0, 24_000..96_000)),
            rms_dbfs(&ch(&two, 0, 24_000..96_000)),
        );
        assert!((a - b).abs() < 0.5, "{mode:?}: {a:.2} vs {b:.2} dB");
    }
}

/// SPEC-PLAY-052 AC3 mid-stream: stereo → `left` at 20 % (the stretcher's input lead is
/// shortest there) with R = −L, so the channel mean is silence. The one-channel engine is
/// crossfaded in only once every frame it was fed is fully matrixed: the left ear holds
/// L's level throughout (it would dip toward the mean of stale stereo frames), and after
/// the swap both ears carry L.
///
/// Round-2 review: a one-channel engine installed before the first `process`, with `left` set
/// before start, plays L from the first frame (the matrix snaps instead of ramping from stereo,
/// whose frames would feed the engine the channel mean).
#[test]
fn left_mid_stream_one_channel_engine_plays_only_left() {
    let l = sine(SR, 6.0, 440.0, 0.3);
    let r: Vec<f32> = l.iter().map(|x| -x).collect();
    let steady = rms_dbfs(&l[SR as usize..2 * SR as usize]);
    for e in [RubberBandEngine::R3Finer, RubberBandEngine::R3Short] {
        let mut c = Chain::new(VecSource::new(stereo(&l, &r)), warmed(e));
        c.set_speed(speed(20.0));
        let mut out = render(&mut c, 480, 24_000, |_, _| {});
        out.resize(2 * 120_000, 0.0);
        let spare = engine(e, 1);
        // The swap and the gated priming (it retries here) make no heap operation.
        assert_no_alloc(|| {
            c.set_channel_mode(ChannelMode::Left);
            assert!(c.swap_stretcher(spare).is_ok());
            for b in out[2 * 24_000..].chunks_mut(2 * 480) {
                assert_eq!(c.process(b).frames, 480);
            }
        });
        assert_eq!(c.stretcher().config().channels, 1, "{e:?}: swapped");
        while c.take_retired().is_some() {}
        let left = channel(&out, 2, 0);
        for at in (12_000..left.len() - 1024).step_by(512) {
            let db = rms_dbfs(&left[at..at + 1024]) - steady;
            assert!(db.abs() < 2.0, "{e:?}: left ear at {at}: {db:.1} dB re L");
        }
        let tail = &out[2 * 96_000..];
        assert!(tail.chunks(2).all(|f| f[0] == f[1]), "{e:?}: equal ears");
        let right = channel(tail, 2, 1);
        let db = rms_dbfs(&right) - steady;
        assert!(
            db.abs() < 1.0,
            "{e:?}: right ear after the swap {db:.1} dB re L"
        );
    }

    {
        let l = sine(SR, 2.0, 440.0, 0.3);
        let r: Vec<f32> = l.iter().map(|x| -x).collect();
        for e in [RubberBandEngine::R3Finer, RubberBandEngine::R3Short] {
            let mut c = Chain::new(VecSource::new(stereo(&l, &r)), warmed(e));
            c.set_channel_mode(ChannelMode::Left);
            c.set_speed(speed(70.0));
            assert!(c.swap_stretcher(engine(e, 1)).is_ok()); // installed before the first process
            let out = render(&mut c, 480, 48_000, |_, _| {});
            let left = channel(&out, 2, 0);
            let start = c.latency_frames();
            let steady = rms_dbfs(&l[..24_000]);
            // Frames 240..720, after the engine's own onset: measured about -2 dB with the snap,
            // -9 dB or lower with a ramp from stereo.
            let db = rms_dbfs(&left[240..720]) - steady;
            assert!(
                db > -5.0,
                "{e:?}: left ear at start {db:.1} dB re L (latency {start})"
            );
        }
    }
}

/// Live round trip: stereo → `left` (one-channel engine swapped in) → stereo. The stereo
/// target is held while the one-channel engine plays (no mono mix), the stereo engine
/// brings the image back, and nothing clicks. Also: a one-channel engine still priming
/// when the settings go back to stereo is dropped.
#[test]
fn channel_mode_round_trip_swaps_engines_without_clicks() {
    let l = sine(SR, 5.0, 440.0, 0.3);
    let r = sine(SR, 5.0, 660.0, 0.3);
    let mut c = Chain::new(
        VecSource::new(stereo(&l, &r)),
        warmed(RubberBandEngine::R3Finer),
    );
    c.set_speed(speed(90.0));
    let mut out = render(&mut c, 480, 24_000, |_, _| {});
    c.set_channel_mode(ChannelMode::Left);
    assert_eq!(c.stretch_channels_pending(), Some(1));
    assert!(
        c.swap_stretcher(engine(RubberBandEngine::R3Finer, 1))
            .is_ok()
    );
    run_to(&mut c, &mut out, 480, 72_000, |_, _| {});
    assert_eq!(c.stretcher().config().channels, 1);
    c.set_channel_mode(ChannelMode::Stereo);
    assert_eq!(c.stretch_channels_pending(), Some(2));
    run_to(&mut c, &mut out, 480, 84_000, |_, _| {});
    assert!(
        out[2 * 48_000..].chunks(2).all(|f| f[0] == f[1]),
        "left, and held while the one-channel engine plays"
    );
    assert!(
        c.swap_stretcher(engine(RubberBandEngine::R3Finer, 2))
            .is_ok()
    );
    run_to(&mut c, &mut out, 480, 150_000, |_, _| {});
    assert_eq!(c.stretch_channels_pending(), None);
    let right = pitch_hz(&ch(&out, 1, 120_000..150_000), SR);
    assert!(
        (right - 660.0).abs() < 5.0,
        "stereo again: R at {right:.1} Hz"
    );
    // Left again, but back to stereo before the one-channel engine is in: it is dropped.
    c.set_channel_mode(ChannelMode::Left);
    assert!(
        c.swap_stretcher(engine(RubberBandEngine::R3Finer, 1))
            .is_ok()
    );
    run_to(&mut c, &mut out, 480, 151_000, |_, _| {});
    c.set_channel_mode(ChannelMode::Stereo);
    run_to(&mut c, &mut out, 480, 200_000, |_, _| {});
    assert_eq!(c.stretcher().config().channels, 2);
    assert_eq!(c.stretch_channels_pending(), None);
    let right = pitch_hz(&ch(&out, 1, 180_000..200_000), SR);
    assert!(
        (right - 660.0).abs() < 5.0,
        "still stereo: R at {right:.1} Hz"
    );
    for k in 0..2 {
        assert_no_clicks(&ch(&out, k, 2000..out.len() / 2), SR);
    }
    while c.take_retired().is_some() {}
}

/// CLAUDE.md rule 3, SPEC-DSP-002 AC2: a long run with sweeps of every effect setter (EQ
/// bands, preamp, presets, EQ bypass, channel modes, balance, mono processing, volume to
/// +12 dB, bypass, speed and pitch) and one-channel/stereo swaps makes no heap operation.
#[test]
fn effect_sweeps_do_not_allocate() {
    let modes = [
        ChannelMode::Stereo,
        ChannelMode::Left,
        ChannelMode::Right,
        ChannelMode::Mono,
        ChannelMode::Swap,
        ChannelMode::Invert,
    ];
    let input = stereo_pattern(SR, 12.0);
    for e in [RubberBandEngine::R3Finer, RubberBandEngine::R3Short] {
        let mut c = Chain::new(VecSource::new(input.clone()), warmed(e));
        let mut spares = [Some(engine(e, 1)), Some(engine(e, 2))];
        let mut buf = vec![0.0f32; 2 * 700];
        let extremes = [(20.0, 1250), (200.0, -1250), (70.0, 300), (130.0, -500)];
        assert_no_alloc(|| {
            for i in 0..600usize {
                let band_db = ((i * 7) % 49) as f32 / 2.0 - 12.0;
                c.set_eq_band(i % 10, band_db);
                c.set_balance(((i * 13) % 201) as f32 - 100.0);
                if i % 25 == 0 {
                    let (pct, cents) = extremes[(i / 25) % extremes.len()];
                    c.set_speed(speed(pct));
                    c.set_pitch(pitch(cents));
                    c.set_eq_preamp(-((i % 13) as f32));
                }
                if i % 50 == 10 {
                    c.apply_eq_preset(&PRESETS[(i / 50) % PRESETS.len()]);
                }
                if i % 30 == 0 && !(180..420).contains(&i) {
                    c.set_channel_mode(modes[(i / 30) % modes.len()]);
                }
                match i {
                    190 => c.set_channel_mode(ChannelMode::Left),
                    200 => assert!(c.swap_stretcher(spares[0].take().expect("spare")).is_ok()),
                    400 => c.set_channel_mode(ChannelMode::Stereo),
                    410 => assert!(c.swap_stretcher(spares[1].take().expect("spare")).is_ok()),
                    _ => {}
                }
                c.set_mono_processing(i % 90 >= 60 && !(180..420).contains(&i));
                c.set_volume_db([-60.0, 0.0, 6.0, 12.0][(i / 20) % 4]);
                if i % 80 == 40 {
                    c.set_bypass(!c.bypass());
                }
                if i % 110 == 55 {
                    c.set_eq_bypass(!c.eq_bypass());
                }
                c.process(&mut buf);
            }
        });
        permit_alloc(|| while c.take_retired().is_some() {});
    }
}

/// M4-08 review: a new chain (a seek, an export) starts at its volume and EQ settings,
/// not gliding from 0 dB / flat over 20 ms (`SPEC-DSP-002`, `SPEC-PLAY-050` AC2).
///
/// `Chain::reset_effects` (the engine calls it on a hard seek): the EQ's filter memory is
/// cleared, so a boosted low band's tail does not ring into what follows; no allocation.
#[test]
fn a_new_chain_starts_at_its_volume_and_eq() {
    let mut c = Chain::new(VecSource::new(tone(1.0)), warmed(RubberBandEngine::R3Finer));
    c.set_volume_db(-40.0);
    c.set_eq_band(4, -12.0); // 500 Hz peak, the 440 Hz tone drops
    c.set_eq_preamp(-6.0);
    let out = render(&mut c, BLOCK, SR as usize, |_, _| {});
    // Level over 10 ms windows: the first 30 ms of sound (after the limiter's look-ahead)
    // match the steady level within the filters' onset (a glide from 0 dB: +40 dB).
    let w = 2 * (SR as usize / 100);
    let start = out.iter().position(|v| *v != 0.0).unwrap_or(0) & !1;
    let first = out[start..start + 3 * w].chunks(w).map(rms_dbfs);
    let steady = rms_dbfs(&out[SR as usize..]);
    for (i, db) in first.enumerate() {
        assert!(
            db <= steady + 3.0,
            "window {i}: {db:.1} dB > {steady:.1} dB"
        );
    }

    {
        let mut x = sine(SR, 0.5, 63.0, 0.5);
        x.resize(2 * x.len(), 0.0);
        let run = |reset: bool| {
            let mut c = Chain::new(VecSource::new(stereo(&x, &x)), Fifo::new(true));
            c.set_eq_band(1, 12.0);
            let t = 24_048;
            render(&mut c, 480, t, |_, _| {});
            let mut tail = vec![0.0f32; 2 * 9_600];
            assert_no_alloc(|| {
                if reset {
                    c.reset_effects();
                }
                for b in tail.chunks_mut(2 * 480) {
                    c.process(b);
                }
            });
            let d = c.latency_frames();
            tail[2 * d..].iter().any(|v| *v != 0.0)
        };
        assert!(run(false), "the boosted band rings on without a reset");
        assert!(!run(true), "reset: silence in, silence out");
    }
}
