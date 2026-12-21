// SPDX-License-Identifier: GPL-3.0-or-later
//! The stem mixer (SPEC-DSP-041 AC4/AC5, SPEC-DSP-001 stage 2, SPEC-DSP-002).

use crate::chain_util::{self, BLOCK, VecSource, run_to, warmed};

use lento_dsp::stem_mix::{MAX_STEM_GAIN_DB, STEM_RAMP_MS};
use lento_dsp::stretch::RubberBandEngine::R3Finer as R3;
use lento_dsp::stretch::Stretcher;
use lento_dsp::{
    Chain, LoopReader, SeekSource, Source, SourceRead, StemMix, StemMixError, StemPcm,
};
use lento_testkit::assert_no_clicks;
use lento_testkit::rt::{assert_no_alloc, count_allocs};
use lento_testkit::signal::{channel, interleave, sine};
use lento_types::{LoopRegion, Pitch, Speed, Time};
use std::time::Instant;

const SR: u32 = 44_100;

/// Read everything in `block`-frame calls; `at(mix, frame)` before each call.
fn drain(mix: &mut StemMix, block: usize, mut at: impl FnMut(&mut StemMix, usize)) -> Vec<f32> {
    let ch = mix.channels();
    let mut out = Vec::new();
    let mut buf = vec![0.0f32; block * ch];
    loop {
        at(mix, out.len() / ch);
        match mix.read(&mut buf) {
            SourceRead::Frames(n) => out.extend_from_slice(&buf[..n * ch]),
            _ => return out,
        }
    }
}

/// Stereo 16-bit stems: stem i is a sine pair at a stem-specific frequency.
fn stereo_stems(n: usize, secs: f64, amp: f32) -> Vec<Vec<i16>> {
    (0..n)
        .map(|i| {
            let l = sine(SR, secs, 220.0 * (i + 1) as f64, amp);
            let r = sine(SR, secs, 330.0 * (i + 1) as f64 + 17.0, amp);
            interleave(&[&l, &r])
                .iter()
                .map(|&x| (x * 32_768.0).round().clamp(-32_768.0, 32_767.0) as i16)
                .collect()
        })
        .collect()
}

/// The plain sum of 16-bit stems, as the mixer must play it at neutral settings.
fn sum16(stems: &[Vec<i16>]) -> Vec<f32> {
    let mut out = vec![0.0f32; stems[0].len()];
    for s in stems {
        for (o, &x) in out.iter_mut().zip(s) {
            *o += f32::from(x) / 32_768.0;
        }
    }
    out
}

fn region(a: f64, b: f64) -> LoopRegion {
    LoopRegion::new(Time::from_secs(a), Time::from_secs(b), Time::from_secs(1e3)).value
}

fn max_diff_dbfs(a: &[f32], b: &[f32]) -> f64 {
    assert_eq!(a.len(), b.len());
    let d = a
        .iter()
        .zip(b)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0f32, f32::max);
    20.0 * f64::from(d).max(1e-12).log10()
}

/// Constant-level mono stems (DC), for exact level checks.
fn dc_mix(levels: &[i16], frames: usize) -> StemMix {
    StemMix::new(levels.iter().map(|&v| vec![v; frames]).collect(), SR, 1).expect("mix")
}

fn last(mix: &mut StemMix) -> f32 {
    let out = drain(mix, 256, |_, _| {});
    *out.last().expect("output")
}

#[test]
fn neutral_mix_nulls_against_the_16_bit_sum_for_any_stem_count() {
    for n in [1, 3, 4, 5] {
        let stems = stereo_stems(n, 1.0, 0.45);
        let want = sum16(&stems);
        let mut mix = StemMix::new(stems, SR, 2).expect("mix");
        assert_eq!(mix.stems(), n);
        let got = drain(&mut mix, 333, |_, _| {});
        let d = max_diff_dbfs(&want, &got);
        assert!(d < -90.0, "{n} stems: null {d:.1} dBFS");
    }
}

#[test]
fn the_sum_is_not_clipped() {
    // Five identical stems near full scale sum to about 5.0: the limiter handles it later.
    let stems = vec![vec![30_000i16; 64]; 5];
    let mut mix = StemMix::new(stems, SR, 1).expect("mix");
    let out = drain(&mut mix, 64, |_, _| {});
    let want = 5.0 * 30_000.0 / 32_768.0;
    assert!(out.iter().all(|&x| (x - want).abs() < 1e-5), "{:?}", out[0]);
}

#[test]
fn from_f32_rounds_and_clips_to_16_bit() {
    let x = [
        0.0,
        1.5,
        -2.0,
        0.4 / 32_768.0,
        0.6 / 32_768.0,
        -0.6 / 32_768.0,
        f32::NAN,
    ];
    let mut mix = StemMix::from_f32(&[&x], SR, 1).expect("mix");
    let out = drain(&mut mix, 16, |_, _| {});
    let want: Vec<f32> = [0i16, 32_767, -32_768, 0, 1, -1, 0]
        .iter()
        .map(|&v| f32::from(v) / 32_768.0)
        .collect();
    assert_eq!(out, want);
}

#[test]
fn rejects_unequal_or_malformed_stems() {
    assert_eq!(
        StemMix::new(vec![], SR, 2).err(),
        Some(StemMixError::NoStems)
    );
    assert_eq!(
        StemMix::new(vec![vec![0; 4]], SR, 0).err(),
        Some(StemMixError::InvalidConfig)
    );
    assert_eq!(
        StemMix::new(vec![vec![0; 4]], 0, 2).err(),
        Some(StemMixError::InvalidConfig)
    );
    assert_eq!(
        StemMix::new(vec![vec![0; 4], vec![0; 5]], SR, 2).err(),
        Some(StemMixError::PartialFrame { stem: 1 })
    );
    assert_eq!(
        StemMix::new(vec![vec![0; 4], vec![0; 4], vec![0; 6]], SR, 2).err(),
        Some(StemMixError::LengthMismatch { stem: 2 })
    );
}

/// M5-16: mixes and clones over one `StemPcm` share its buffers. A second mix allocates
/// only its per-stem state (one box), never a sample buffer; the mixes are independent.
#[test]
fn mixes_over_one_stem_pcm_share_the_buffers() {
    let pcm = StemPcm::new(stereo_stems(3, 0.5, 0.3), SR, 2).expect("pcm");
    assert_eq!((pcm.stems(), pcm.channels(), pcm.sample_rate()), (3, 2, SR));
    assert_eq!(pcm.frames(), u64::from(SR) / 2);
    let mut a = StemMix::from_pcm(&pcm);
    let (mut b, allocs) = count_allocs(|| StemMix::from_pcm(&pcm));
    assert_eq!(allocs, 1, "the second mix copied samples");
    let copy = count_allocs(|| pcm.clone());
    assert_eq!(copy.1, 0, "a clone copied samples");
    assert!(a.shares(&pcm) && b.shares(&pcm) && b.shares(&copy.0));
    for i in 0..3 {
        let (x, y) = (
            pcm.samples(i).expect("stem"),
            copy.0.samples(i).expect("stem"),
        );
        assert_eq!(x.as_ptr(), y.as_ptr());
    }
    let other = StemPcm::new(stereo_stems(3, 0.5, 0.3), SR, 2).expect("pcm");
    assert!(
        !a.shares(&other),
        "equal samples in other buffers are not shared"
    );
    // Independent settings over the same samples.
    b.set_mute(0, true);
    let (ra, rb) = (drain(&mut a, 512, |_, _| {}), drain(&mut b, 512, |_, _| {}));
    assert_ne!(ra, rb);
    assert_eq!(
        StemPcm::from_f32(&[&[0.0; 4], &[0.0; 6]], SR, 2).err(),
        Some(StemMixError::LengthMismatch { stem: 1 })
    );
}

#[test]
fn solo_plays_only_soloed_stems_at_their_gains_else_mute_applies() {
    let levels = [1_000i16, 2_000, 4_000, 8_000, 16_000];
    let v = |i: usize| f32::from(levels[i]) / 32_768.0;
    let frames = SR as usize; // long enough for every glide to settle
    let check = |setup: &dyn Fn(&mut StemMix), want: f32, what: &str| {
        let mut mix = dc_mix(&levels, frames);
        mix.read(&mut [0.0; 1]); // started: the settings glide
        setup(&mut mix);
        let got = last(&mut mix);
        assert!((got - want).abs() < 1e-5, "{what}: {got} vs {want}");
    };
    check(
        &|m| m.set_mute(1, true),
        v(0) + v(2) + v(3) + v(4),
        "mute 1",
    );
    let half = 10f32.powf(-6.0 / 20.0);
    check(
        &|m| {
            m.set_mute(2, true);
            m.set_solo(2, true);
            m.set_solo(4, true);
            m.set_gain_db(4, -6.0);
        },
        v(2) + v(4) * half,
        "solo 2 (muted) and 4 at -6 dB",
    );
    check(
        &|m| {
            m.set_solo(0, true);
            m.set_solo(0, false);
            m.set_mute(3, true);
        },
        v(0) + v(1) + v(2) + v(4),
        "unsolo restores mutes",
    );
    check(
        &|m| {
            assert_eq!(m.set_gain_db(0, f32::NEG_INFINITY), Some(f32::NEG_INFINITY));
            assert_eq!(m.set_gain_db(1, 10.0), Some(MAX_STEM_GAIN_DB));
            assert_eq!(m.set_gain_db(1, f32::NAN), Some(MAX_STEM_GAIN_DB));
            assert_eq!(m.set_gain_db(5, 0.0), None);
            m.set_mute(9, true);
            m.set_solo(9, true);
        },
        v(1) * 10f32.powf(MAX_STEM_GAIN_DB / 20.0) + v(2) + v(3) + v(4),
        "-inf, clamp to +6, NaN and bad index ignored",
    );
}

#[test]
fn settings_before_the_first_read_apply_at_once() {
    let mut mix = dc_mix(&[16_000, 8_000], 64);
    mix.set_mute(0, true);
    let mut out = [0.0f32; 1];
    mix.read(&mut out);
    assert_eq!(out[0], 8_000.0 / 32_768.0);
}

#[test]
fn changes_glide_over_at_least_10_ms() {
    let ramp = (STEM_RAMP_MS / 1000.0 * f64::from(SR)).round() as usize;
    let ten_ms = SR as usize / 100;
    assert!(ramp >= ten_ms);
    let mut mix = dc_mix(&[16_000, 8_000], SR as usize / 2);
    let at = 1_000;
    let out = drain(&mut mix, 100, |m, f| {
        if f == at {
            m.set_mute(0, true);
        }
    });
    let (full, rest) = ((16_000.0 + 8_000.0) / 32_768.0, 8_000.0 / 32_768.0);
    assert_eq!(out[at - 1], full);
    assert!(
        out[at + ten_ms - 1] > rest + 1e-4,
        "reached the target before 10 ms"
    );
    assert!(
        (out[at + ramp] - rest).abs() < 1e-6,
        "settled after the glide"
    );
    assert!(
        out[at..at + ramp].windows(2).all(|w| w[1] <= w[0]),
        "monotonic glide"
    );
}

#[test]
fn gain_sweeps_mute_and_solo_toggles_at_full_scale_have_no_clicks() {
    for n in [3, 5] {
        let stems = stereo_stems(n, 3.0, 0.99);
        let mut mix = StemMix::new(stems, SR, 2).expect("mix");
        let step = SR as usize / 10; // a toggle every 100 ms
        let out = drain(&mut mix, 64, |m, f| {
            let k = f / step;
            if f % step < 64 {
                let s = k % n;
                match (k / n) % 3 {
                    0 => m.set_mute(s, k.is_multiple_of(2)),
                    1 => m.set_solo(s, !k.is_multiple_of(2)),
                    _ => {
                        m.set_mute(s, false);
                        m.set_solo(s, false);
                    }
                }
            }
            // A continuous sweep of stem 0 from -60 to +6 dB and back every second.
            let t = (f % SR as usize) as f32 / SR as f32;
            m.set_gain_db(0, -60.0 + 66.0 * (1.0 - (2.0 * t - 1.0).abs()));
        });
        for c in 0..2 {
            assert_no_clicks(&channel(&out, 2, c), SR);
        }
    }
}

#[test]
fn loop_reader_over_the_mix_matches_it_over_the_summed_signal() {
    let stems = stereo_stems(3, 2.0, 0.3);
    let summed = sum16(&stems);
    let region = region(0.5, 1.2);
    let run = |src: &mut dyn FnMut(&mut [f32]) -> SourceRead| {
        let mut out = vec![0.0f32; 2 * SR as usize * 3];
        let mut done = 0;
        let len = out.len();
        while done < len {
            match src(&mut out[done..(done + 2 * 500).min(len)]) {
                SourceRead::Frames(n) => done += 2 * n,
                _ => break,
            }
        }
        out
    };
    let mut a = LoopReader::new(StemMix::new(stems, SR, 2).expect("mix"), SR, 2);
    let mut b = LoopReader::new(VecSource::new(summed), SR, 2);
    for r in [&mut a as &mut dyn LoopSet, &mut b] {
        r.arm(region);
    }
    let x = run(&mut |o| a.read(o));
    let y = run(&mut |o| b.read(o));
    assert!(max_diff_dbfs(&y, &x) < -120.0, "loop over the mix differs");
    // The mix settings reach the source through the reader.
    a.inner_mut().set_mute(0, true);
    assert!(a.inner().muted(0));
}

trait LoopSet {
    fn arm(&mut self, region: LoopRegion);
}

impl<R: SeekSource> LoopSet for LoopReader<R> {
    fn arm(&mut self, region: LoopRegion) {
        self.set_loop(Some(region));
        self.seek(0);
    }
}

/// AC5: the mix feeds the normal chain (speed, pitch, loop, EQ) through one stretcher, and
/// plays exactly as the chain over the pre-summed signal. Mix settings reach the source
/// through `chain.source_mut().inner_mut()` while the chain plays.
#[test]
fn mix_feeds_one_chain_like_the_summed_signal() {
    let stems = stereo_stems(3, 2.0, 0.3);
    let summed = sum16(&stems);
    let sr = chain_util::SR;
    let mix = StemMix::new(stems, sr, 2).expect("mix");
    let mut a = Chain::new(LoopReader::new(mix, sr, 2), warmed(R3));
    let mut b = Chain::new(LoopReader::new(VecSource::new(summed), sr, 2), warmed(R3));
    let frames = 3 * sr as usize;
    let (mut x, mut y) = (Vec::new(), Vec::new());
    a.setup(region(0.4, 1.1));
    b.setup(region(0.4, 1.1));
    run_to(&mut a, &mut x, BLOCK, frames, |_, _| {});
    run_to(&mut b, &mut y, BLOCK, frames, |_, _| {});
    assert_eq!(x.len(), y.len());
    assert!(max_diff_dbfs(&y, &x) < -90.0, "chain over the mix differs");
    // Muting a stem mid-play changes the output and stays click-free.
    let before = x.len();
    run_to(&mut a, &mut x, BLOCK, frames + sr as usize / 2, |c, f| {
        if f >= frames + 1_000 {
            c.source_mut().inner_mut().set_mute(1, true);
        }
    });
    run_to(&mut b, &mut y, BLOCK, frames + sr as usize / 2, |_, _| {});
    assert!(a.source_mut().inner().muted(1));
    assert!(
        max_diff_dbfs(&y[before..], &x[before..]) > -40.0,
        "mute had no effect"
    );
    for c in 0..2 {
        assert_no_clicks(&channel(&x[before..], 2, c), sr);
    }
}

/// The same speed, pitch, EQ and loop on both chains of the test above.
trait Setup {
    fn setup(&mut self, region: LoopRegion);
}

impl<R: SeekSource, S: Stretcher> Setup for Chain<LoopReader<R>, S> {
    fn setup(&mut self, region: LoopRegion) {
        self.set_speed(Speed::from_ratio(0.7).value);
        self.set_pitch(Pitch::from_cents(-200).value);
        self.set_eq_band(5, 6.0);
        self.source_mut().set_loop(Some(region));
    }
}

#[test]
fn read_seek_and_setters_do_not_allocate() {
    let stems = stereo_stems(4, 0.5, 0.5);
    let mut r = LoopReader::new(StemMix::new(stems, SR, 2).expect("mix"), SR, 2);
    let region = region(0.1, 0.3);
    let mut buf = vec![0.0f32; 2 * 512];
    assert_no_alloc(|| {
        for i in 0..60usize {
            let m = r.inner_mut();
            m.set_gain_db(i % 4, -6.0 + (i % 7) as f32);
            m.set_mute((i + 1) % 4, i.is_multiple_of(2));
            m.set_solo((i + 2) % 4, i.is_multiple_of(3));
            if i == 5 {
                r.set_loop(Some(region));
            }
            if i == 40 {
                r.seek(100);
                r.inner_mut().seek(200);
            }
            let _ = r.read(&mut buf);
        }
    });
}

/// Per-block cost of the mixer for 4 and 8 stereo stems at 44.1 kHz (512-frame blocks),
/// settled and with every stem gliding. Stems are 60 s (well past the caches); a 4-minute
/// song with 4 stems is about 85 MB of i16. Reported with `--nocapture`; the bound is loose
/// (debug builds, busy hosts): 10 % of the block's 11.6 ms.
#[test]
fn mixer_cost_per_block_for_4_and_8_stems() {
    const BLOCK: usize = 512;
    let frames = 60 * SR as usize;
    for n in [4, 8] {
        let mut seed = 0x1234_5678u32;
        let stems: Vec<Vec<i16>> = (0..n)
            .map(|_| {
                (0..2 * frames)
                    .map(|_| {
                        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        (seed >> 18) as i16
                    })
                    .collect()
            })
            .collect();
        let mut mix = StemMix::new(stems, SR, 2).expect("mix");
        let mut buf = vec![0.0f32; 2 * BLOCK];
        for gliding in [false, true] {
            mix.seek(0);
            let (mut blocks, mut worst) = (0u32, 0f64);
            let t0 = Instant::now();
            for b in 0u32.. {
                if gliding && b.is_multiple_of(8) {
                    for s in 0..n {
                        mix.set_gain_db(s, if b.is_multiple_of(16) { -3.0 } else { 0.0 });
                    }
                }
                let t = Instant::now();
                if !matches!(mix.read(&mut buf), SourceRead::Frames(_)) {
                    break;
                }
                worst = worst.max(t.elapsed().as_secs_f64());
                blocks += 1;
            }
            let mean = t0.elapsed().as_secs_f64() / f64::from(blocks);
            let budget = BLOCK as f64 / f64::from(SR);
            eprintln!(
                "{n} stems{}: mean {:.1} µs, worst {:.1} µs per {BLOCK}-frame block ({:.2} % of {:.1} ms)",
                if gliding { " gliding" } else { "" },
                mean * 1e6,
                worst * 1e6,
                100.0 * mean / budget,
                budget * 1e3,
            );
            assert!(mean < 0.1 * budget, "{n} stems: mean {mean:.6} s per block");
        }
    }
}

#[test]
fn nested_names_give_parents_and_resolve_skips_a_parent_with_children() {
    let pcm = StemPcm::new(vec![vec![0i16; 8]; 4], 48_000, 2).expect("valid stems");
    assert_eq!(pcm.parents(), [None; 4]);
    assert_eq!(
        pcm.clone().nested(&["a", "b"]).expect_err("name count"),
        StemMixError::NameCount
    );
    let pcm = pcm
        .nested(&["vocals", "drums", "vocals/lead", "vocals/backing"])
        .expect("valid stems");
    assert_eq!(pcm.parents(), [None, None, Some(0), Some(0)]);
    let r = pcm.resolve(&[lento_types::StemLevel::default(); 4]);
    assert!(r[0].mute && !r[1].mute && !r[2].mute && !r[3].mute);
}
