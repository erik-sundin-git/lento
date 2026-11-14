// SPDX-License-Identifier: GPL-3.0-or-later
//! Loop export (SPEC-EXP-021, SPEC-LOOP-010/011/012): pre-roll, gap and count-in on the
//! same chain as playback. A 240 BPM click track (clicks at 0.125 s + k * 0.25 s), looped
//! over [0.5, 1.5) s: four clicks a pass, the first 0.125 s after A.
#![allow(clippy::unwrap_used)] // Tests panic on purpose.

mod common;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use slowdown_dsp::GapLen;
use slowdown_dsp::stretch::{Stretcher, build_live};
use slowdown_render::{LoopExport, Rendered, Settings, render};
use slowdown_testkit::{audible_onsets, seam::bpm_click_track, signal::interleave};
use slowdown_types::{LoopRegion, Speed, Time};

use common::{SR, pcm_of};

static N: AtomicUsize = AtomicUsize::new(0);

fn region() -> LoopRegion {
    LoopRegion::new(
        Time::from_secs(0.5),
        Time::from_secs(1.5),
        Time::from_secs(2.0),
    )
    .value
}

fn run(speed: f64, l: LoopExport) -> Rendered {
    let c = bpm_click_track(SR, 2.0, 240.0, 0, 0.8);
    let pcm = pcm_of(
        &interleave(&[&c, &c]),
        &format!("loop-export-{}", N.fetch_add(1, Ordering::Relaxed)),
    );
    let s = Settings {
        speed: Speed::from_ratio(speed).value,
        loop_export: Some(l),
        ..Settings::default()
    };
    render(&pcm, &s, &AtomicBool::new(false), &mut |_| {}).unwrap()
}

fn secs(r: &Rendered) -> f64 {
    r.frames() as f64 / f64::from(SR)
}

fn onsets(r: &Rendered) -> Vec<f64> {
    let left: Vec<f32> = r.samples.iter().step_by(2).copied().collect();
    audible_onsets(&left, SR)
}

fn near(got: f64, want: f64, what: &str) {
    assert!((got - want).abs() <= 0.002, "{what}: {got} vs {want}");
}

#[test]
fn passes_without_extras_are_exactly_the_loop() {
    for (speed, want) in [(1.0, 3.0), (0.5, 6.0), (1.5, 2.0)] {
        near(
            secs(&run(speed, LoopExport::new(region(), 3))),
            want,
            "length",
        );
    }
    near(
        secs(&run(1.0, LoopExport::new(region(), 1))),
        1.0,
        "one pass",
    );
}

#[test]
fn pre_roll_starts_before_a_and_every_pass_adds_to_each() {
    let mut l = LoopExport::new(region(), 3);
    l.pre_roll = 0.25;
    let r = run(1.0, l);
    near(secs(&r), 3.25, "pre-roll once");
    // Song 0.25 s is A - pre-roll: the click at song 0.375 s plays at 0.125 s.
    let on = onsets(&r);
    near(on[0], 0.125, "first click");
    assert_eq!(on.len(), 13, "5 clicks in the first pass, then 4 and 4");
    l.pre_roll_every_pass = true;
    near(secs(&run(1.0, l)), 3.75, "pre-roll every pass");
    near(secs(&run(0.5, l)), 7.5, "pre-roll every pass at 50 %");
}

#[test]
fn a_gap_lengthens_each_pass_by_its_output_time() {
    let mut l = LoopExport::new(region(), 3);
    l.gap = Some(GapLen::Seconds(0.3));
    near(secs(&run(1.0, l)), 3.6, "0.3 s gaps");
    near(secs(&run(0.5, l)), 6.6, "0.3 s gaps at 50 %");
    // Beats are song time over the speed: two beats of 0.25 s at 50 % are 1 s each.
    l.gap = Some(GapLen::Beats(2.0));
    l.beat_secs = Some(0.25);
    near(secs(&run(0.5, l)), 8.0, "two-beat gaps at 50 %");
    let r = run(1.0, l);
    near(secs(&r), 4.0, "two-beat gaps at 100 %");
    let on = onsets(&r);
    assert_eq!(on.len(), 12);
    // The last click of a pass to the first of the next: a beat plus the 0.5 s gap.
    near(on[4] - on[3], 0.25 + 0.5, "across the gap");
}

#[test]
fn the_count_in_ends_one_beat_before_a() {
    let mut l = LoopExport::new(region(), 2);
    l.beat_secs = Some(0.25);
    l.count_in = 4;
    let r = run(1.0, l);
    near(secs(&r), 1.0 + 2.0, "four beats of count-in");
    let on = onsets(&r);
    assert_eq!(on.len(), 4 + 8, "4 clicks, then 4 a pass");
    for i in 0..3 {
        near(on[i + 1] - on[i], 0.25, "count-in beat");
    }
    // A's first click is 0.125 s after A, and A is one beat after the last count-in click.
    near(on[4] - on[3], 0.25 + 0.125, "last click to A's click");
    // Not before every pass: nothing but the song between the passes.
    near(on[8] - on[7], 0.25, "no count-in at the wrap");
    l.count_in_every_pass = true;
    let r = run(1.0, l);
    near(
        secs(&r),
        1.0 + 2.0 + 1.0,
        "count-in before the second pass too",
    );
    let on = onsets(&r);
    assert_eq!(on.len(), 4 + 4 + 4 + 4);
    near(
        on[12] - on[11],
        0.25 + 0.125,
        "second count-in ends a beat before A",
    );
}

#[test]
fn zero_passes_and_offline_are_refused() {
    let c = bpm_click_track(SR, 2.0, 240.0, 0, 0.8);
    let pcm = pcm_of(&interleave(&[&c, &c]), "loop-refused");
    let mut s = Settings {
        loop_export: Some(LoopExport::new(region(), 0)),
        ..Settings::default()
    };
    assert!(render(&pcm, &s, &AtomicBool::new(false), &mut |_| {}).is_err());
    s.loop_export = Some(LoopExport::new(region(), 1));
    s.offline_stretch = true;
    assert!(render(&pcm, &s, &AtomicBool::new(false), &mut |_| {}).is_err());
}

/// SPEC-LOOP-012 AC3 / SPEC-EXP-021 AC3 at other speeds: the last count-in click is one
/// beat before A's audible onset; the length is the passes plus the count-in.
#[test]
fn the_count_in_keeps_time_at_other_speeds() {
    for speed in [0.5, 1.5] {
        let mut l = LoopExport::new(region(), 1);
        l.beat_secs = Some(0.25);
        l.count_in = 4;
        let r = run(speed, l);
        let beat = 0.25 / speed;
        let on = onsets(&r);
        assert_eq!(on.len(), 8, "{on:?}");
        // A's first click is 0.125 s (song) after A.
        near(
            on[4] - on[3],
            beat + 0.125 / speed,
            "last click to A's click",
        );
        // SPEC-EXP-021 AC3 length (count-in + pass), plus the engine's early onset: R3 plays
        // A's transient `-bias` s before the frame stamped A (measured: 6 ms at 50 %, 0.4 ms
        // at 150 %), and the chain lengthens the lead by it so the first click is not cut
        // (dsp.md, owner decision M2-05b3). The export keeps that, as playback does, so the
        // length is AC3's within 1 ms plus `-bias`, never less (measured 4.006 s at 50 %).
        let mut st = build_live(SR, 2, slowdown_types::Quality::Best).unwrap();
        st.set_speed(speed);
        let early = (-st.onset_bias()).max(0.0);
        let want = 4.0 * beat + 1.0 / speed;
        let extra = secs(&r) - want;
        assert!(
            extra >= -0.001 && extra <= early + 0.001,
            "length {} vs {want} + {early}",
            secs(&r)
        );
    }
}
