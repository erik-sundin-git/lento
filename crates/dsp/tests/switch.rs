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

mod chain_util;

use chain_util::{SR, VecSource, tone, warmed};
use slowdown_dsp::chain::{Chain, Source};
use slowdown_dsp::stretch::{RubberBandEngine, Stretcher};
use slowdown_testkit::signal::{channel, click_positions, click_track, interleave};
use slowdown_testkit::{assert_no_clicks, onsets};
use slowdown_types::{Pitch, Speed};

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
    onsets(&left, SR)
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
