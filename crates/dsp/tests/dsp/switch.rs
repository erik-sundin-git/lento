// SPDX-License-Identifier: GPL-3.0-or-later
//! Switches keep the playhead (review M1-06 #1/#2): a quality swap (SPEC-PLAY-040 AC1)
//! and bypass toggles (SPEC-PLAY-041) crossfade between aligned lanes, so the music
//! neither jumps nor repeats, and nothing clicks.
//!
//! Method: a click track runs through the chain while [`Chain::source_position`] is
//! logged every 32 frames. Each onset in the output (testkit, energy based) is mapped
//! back through the logged position to the source frame it plays; its error against the
//! nearest source click is the playhead error. The spread of those errors over the run
//! is the jump; each source click must appear exactly once, in order.

use crate::chain_util;

use chain_util::{SR, VecSource, tone, warmed};
use lento_dsp::chain::{Chain, Source};
use lento_dsp::stretch::{RubberBandEngine, Stretcher};
use lento_testkit::measure::rms_dbfs;
use lento_testkit::signal::{channel, click_positions, click_track, interleave};
use lento_testkit::{assert_no_clicks, audible_onsets};
use lento_types::{Pitch, Speed};

const LOG: usize = 32;
const SECS: f64 = 4.0;
const PERIOD: f64 = 0.25;

/// Render `frames` frames in `LOG`-frame blocks, calling `at(chain, frame)` before each,
/// and return the output and the source position before each block.
fn run<Src: Source, S: Stretcher>(
    chain: &mut Chain<Src, S>,
    frames: usize,
    mut at: impl FnMut(&mut Chain<Src, S>, usize),
) -> (Vec<f32>, Vec<f64>) {
    let (mut out, mut pos) = (vec![0.0f32; 2 * frames], Vec::new());
    for (i, block) in out.chunks_mut(2 * LOG).enumerate() {
        at(chain, i * LOG);
        pos.push(chain.source_position());
        chain.process(block);
    }
    (out, pos)
}

/// Playhead errors in ms, one per output onset, plus the click index each maps to.
fn playhead(out: &[f32], pos: &[f64], latency: usize) -> Vec<(usize, f64)> {
    let clicks = click_positions(SR, SECS, PERIOD);
    let left = channel(out, 2, 0);
    audible_onsets(&left, SR)
        .into_iter()
        .filter_map(|t| {
            let f = (t * f64::from(SR)).round() as usize;
            let f = f.checked_sub(latency)?;
            let (b, r) = (f / LOG, (f % LOG) as f64 / LOG as f64);
            let p = match (pos.get(b), pos.get(b + 1)) {
                (Some(a), Some(c)) => a + (c - a) * r,
                _ => return None,
            };
            let (j, &c) = clicks
                .iter()
                .enumerate()
                .min_by(|a, b| (*a.1 as f64 - p).abs().total_cmp(&(*b.1 as f64 - p).abs()))?;
            Some((j, (p - c as f64) * 1000.0 / f64::from(SR)))
        })
        .collect()
}

/// Assert every click appears once, in order, and the playhead error spread ≤ 20 ms.
/// Returns the spread in ms.
fn check(what: &str, errs: &[(usize, f64)]) -> f64 {
    assert!(errs.len() > 8, "{what}: only {} onsets", errs.len());
    for w in errs.windows(2) {
        assert_eq!(
            w[1].0,
            w[0].0 + 1,
            "{what}: click repeated or skipped: {errs:?}"
        );
    }
    let (lo, hi) = errs
        .iter()
        .fold((f64::MAX, f64::MIN), |(l, h), e| (l.min(e.1), h.max(e.1)));
    eprintln!(
        "{what}: playhead error {lo:.2}..{hi:.2} ms, jump {:.2} ms",
        hi - lo
    );
    assert!(
        hi - lo <= 20.0,
        "{what}: playhead jumps {:.1} ms: {errs:?}",
        hi - lo
    );
    assert!(
        lo.abs().max(hi.abs()) <= 20.0,
        "{what}: playhead off: {errs:?}"
    );
    hi - lo
}

fn clicks_in() -> Vec<f32> {
    let x = click_track(SR, SECS, PERIOD, 0.8);
    interleave(&[&x, &x])
}

/// The chain at 75% speed, with swaps R3 finer → R3 short → R3 finer at 1 s and 2 s of
/// output, over `input`.
fn swapping(input: Vec<f32>) -> (Vec<f32>, Vec<f64>, usize) {
    let mut chain = Chain::new(VecSource::new(input), warmed(RubberBandEngine::R3Finer));
    chain.set_speed(Speed::from_percent(75.0).value);
    let mut spares = vec![
        warmed(RubberBandEngine::R3Finer),
        warmed(RubberBandEngine::R3Short),
    ];
    let (out, pos) = run(
        &mut chain,
        (SECS / 0.75 * f64::from(SR)) as usize - 4800,
        |c, f| {
            if f % 48_000 == 0 && f > 0 && !spares.is_empty() {
                drop(c.take_retired());
                let s = spares.pop().expect("spare");
                assert!(c.swap_stretcher(s).is_ok());
            }
        },
    );
    assert!(chain.take_retired().is_some(), "the swaps completed");
    let d = chain.latency_frames();
    (out, pos, d)
}

/// SPEC-PLAY-040 AC1: a quality swap moves the playhead by ≤ 20 ms and does not click.
#[test]
fn quality_swap_keeps_the_playhead() {
    let (out, pos, d) = swapping(clicks_in());
    check("swap", &playhead(&out, &pos, d));
    let (out, _, _) = swapping(tone(SECS));
    assert_no_clicks(&channel(&out, 2, 0)[4096..], SR);
}

/// The chain at 75% speed and +200 c, toggling bypass every 0.6 s of output.
fn toggling(input: Vec<f32>) -> (Vec<f32>, Vec<f64>, usize) {
    let mut chain = Chain::new(VecSource::new(input), warmed(RubberBandEngine::R3Finer));
    chain.set_speed(Speed::from_percent(75.0).value);
    chain.set_pitch(Pitch::from_cents(200).value);
    let (out, pos) = run(&mut chain, (SECS * 0.9 * f64::from(SR)) as usize, |c, f| {
        c.set_bypass((f / 28_800) % 2 == 1);
    });
    let d = chain.latency_frames();
    (out, pos, d)
}

/// SPEC-PLAY-041 ("keeping the position") / AC2: bypass toggles neither jump nor repeat
/// audio (≤ 20 ms) and do not click.
#[test]
fn bypass_toggles_keep_the_playhead() {
    let (out, pos, d) = toggling(clicks_in());
    check("bypass", &playhead(&out, &pos, d));
    let (out, _, _) = toggling(tone(SECS));
    assert_no_clicks(&channel(&out, 2, 0)[4096..], SR);
}

/// Peak and RMS of every 10 ms window of `x` from `from`, in dB relative to a 0.5 sine.
fn level_range(x: &[f32], from: usize) -> (f64, f64, f64, f64) {
    let (peak_ref, rms_ref) = (20.0 * 0.5f64.log10(), rms_dbfs(&[0.5, -0.5]) - 3.0103);
    let (mut p, mut r) = ((f64::MAX, f64::MIN), (f64::MAX, f64::MIN));
    for w in x[from..].as_chunks::<480>().0 {
        let pk = 20.0 * f64::from(w.iter().fold(0.0f32, |m, v| m.max(v.abs()))).log10() - peak_ref;
        let rm = rms_dbfs(w) - rms_ref;
        p = (p.0.min(pk), p.1.max(pk));
        r = (r.0.min(rm), r.1.max(rm));
    }
    (p.0, p.1, r.0, r.1)
}

/// Review round 2 #2: the crossfade is equal-gain on aligned (coherent) lanes, so peak
/// and RMS stay within ±0.5 dB of steady state through every kind of switch: into and
/// out of neutral, bypass on and off, and a quality swap.
#[test]
fn switches_keep_the_level() {
    type Step = fn(&mut Chain<VecSource, lento_dsp::stretch::RubberBand>, usize);
    let cases: [(&str, f64, Step); 3] = [
        ("neutral", 80.0, |c, f| {
            let pct = if (24_000..96_000).contains(&f) {
                100.0
            } else {
                80.0
            };
            c.set_speed(Speed::from_percent(pct).value);
        }),
        ("bypass", 75.0, |c, f| {
            c.set_bypass((24_000..72_000).contains(&f))
        }),
        ("swap", 75.0, |c, f| {
            if f == 24_000 {
                assert!(c.swap_stretcher(warmed(RubberBandEngine::R3Short)).is_ok());
            }
        }),
    ];
    for (what, pct, step) in cases {
        let mut chain = Chain::new(
            VecSource::new(tone(SECS)),
            warmed(RubberBandEngine::R3Finer),
        );
        chain.set_speed(Speed::from_percent(pct).value);
        // Frames where a switch (dry lane in or out, or the swap's engine) takes over.
        let (mut marks, mut dry) = (Vec::new(), false);
        let (out, _) = run(&mut chain, 120_000, |c, f| {
            step(c, f);
            if c.plays_dry() != dry || (what == "swap" && f == 24_000) {
                dry = c.plays_dry();
                marks.push(f);
            }
        });
        assert!(!marks.is_empty(), "{what}: no switch happened");
        let left = channel(&out, 2, 0);
        // From each switch through 100 ms after its crossfade (the swap: from its request
        // through its scheduled start), leaving out the engine's own level wobble on
        // speed steps, which is there with or without a switch.
        let mut range = (f64::MAX, f64::MIN);
        for &m in &marks {
            let len = if what == "swap" { 24_000 } else { 5_760 };
            let (p0, p1, r0, r1) = level_range(&left[..(m + len).min(left.len())], m);
            range = (range.0.min(p0.min(r0)), range.1.max(p1.max(r1)));
        }
        eprintln!(
            "{what}: level {:+.2}..{:+.2} dB around {} switch(es)",
            range.0,
            range.1,
            marks.len()
        );
        assert!(
            range.0 >= -0.5 && range.1 <= 0.5,
            "{what}: level off: {range:?}"
        );
        assert_no_clicks(&left[4096..], SR);
    }
}

/// Review round 2 #3: speed swept 98% → 102% → 98% passes 100.0% without the dry lane
/// flapping in (the neutral hold); dwelling at 100% switches once in and once out, with
/// steady level and no clicks.
#[test]
fn neutral_does_not_flap() {
    let mut chain = Chain::new(
        VecSource::new(tone(SECS)),
        warmed(RubberBandEngine::R3Short),
    );
    chain.set_speed(Speed::from_percent(98.0).value);
    let (mut marks, mut dry) = (Vec::new(), false);
    let sweep = |f: usize| {
        // 0.1 % per 512 frames, a triangle 98 → 102 → 98 (40 steps each way).
        let step = (f / 512) % 80;
        let tenths = if step < 40 {
            980 + step
        } else {
            1020 - (step - 40)
        };
        tenths as f64 / 10.0
    };
    let (out, _) = run(&mut chain, 150_000, |c, f| {
        // Three sweeps, then dwell at 100% for 0.5 s, then 98%.
        let pct = match f {
            0..96_000 => sweep(f),
            96_000..120_000 => 100.0,
            _ => 98.0,
        };
        c.set_speed(Speed::from_percent(pct).value);
        if c.plays_dry() != dry {
            dry = !dry;
            marks.push(f);
        }
    });
    eprintln!("neutral sweep: switches at {marks:?}");
    assert_eq!(marks.len(), 2, "one switch into the dwell, one out");
    let left = channel(&out, 2, 0);
    let (mut p0, mut p1, mut r0, mut r1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    for &m in &marks {
        let w = level_range(&left[..m + 5_760], m);
        (p0, p1, r0, r1) = (p0.min(w.0), p1.max(w.1), r0.min(w.2), r1.max(w.3));
    }
    eprintln!("neutral switches: peak {p0:+.2}..{p1:+.2} dB, rms {r0:+.2}..{r1:+.2} dB");
    for v in [p0, p1, r0, r1] {
        assert!(v.abs() <= 0.5, "level off by {v:.2} dB");
    }
    assert_no_clicks(&left[4096..], SR);
}
