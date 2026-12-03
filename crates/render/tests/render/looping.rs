// SPDX-License-Identifier: GPL-3.0-or-later
//! Loop export (SPEC-EXP-021, SPEC-LOOP-010/011/012): pre-roll, gap and count-in on the
//! same chain as playback. A 240 BPM click track (clicks at 0.125 s + k * 0.25 s), looped
//! over [0.5, 1.5) s: four clicks a pass, the first 0.125 s after A.
#![allow(clippy::unwrap_used)] // Tests panic on purpose.

use crate::common;

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use lento_dsp::GapLen;
use lento_dsp::stretch::{Stretcher, build_live};
use lento_render::{LoopExport, MAX_PASSES, Rendered, Settings, TrainerExport, render};
use lento_testkit::{audible_onsets, seam::bpm_click_track, signal::interleave};
use lento_types::{LoopRegion, Speed, Time};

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
        let mut st = build_live(SR, 2, lento_types::Quality::Best).unwrap();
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

fn trainer(start: f64, target: f64, step: f64, every: u32) -> TrainerExport {
    TrainerExport::new(
        Speed::from_percent(start).value,
        Speed::from_percent(target).value,
        step,
        every,
    )
}

#[test]
fn spec_exp_021_ac1_ac3_up_to_999_passes_and_the_length_formula() {
    // 5 passes of 1 s, pre-roll 0.25 s once and 0.2 s gaps at 65 % (count-in: see below).
    let mut l = LoopExport::new(region(), 5);
    l.pre_roll = 0.25;
    l.gap = Some(GapLen::Seconds(0.2));
    let r = run(0.65, l);
    near(
        secs(&r),
        (0.25 + 5.0) / 0.65 + 4.0 * 0.2,
        "pre-roll + 5 passes + 4 gaps",
    );
    // The cap: 999 is the most (a short loop keeps this quick), 1000 is refused.
    let tiny = LoopRegion::new(
        Time::from_secs(0.5),
        Time::from_secs(0.55),
        Time::from_secs(2.0),
    )
    .value;
    near(
        secs(&run(1.0, LoopExport::new(tiny, 999))),
        49.95,
        "999 passes",
    );
    let c = bpm_click_track(SR, 2.0, 240.0, 0, 0.8);
    let pcm = pcm_of(&interleave(&[&c, &c]), "loop-export-cap");
    let s = Settings {
        loop_export: Some(LoopExport::new(tiny, 1000)),
        ..Settings::default()
    };
    assert!(render(&pcm, &s, &AtomicBool::new(false), &mut |_| {}).is_err());
}

#[test]
fn train_001_ac8_the_worked_example_has_the_right_passes_and_speeds() {
    let t = trainer(60.0, 70.0, 5.0, 2);
    let pct = |k| t.speed_for_pass(k).percent();
    let got: Vec<f64> = (0..8).map(pct).collect();
    assert_eq!(got, [60.0, 60.0, 65.0, 65.0, 70.0, 70.0, 70.0, 70.0]);
    assert_eq!(t.passes(), 6, "ramp passes plus 2 at the target");
    let down = trainer(100.0, 90.0, 5.0, 1);
    assert_eq!((down.speed_for_pass(1).percent(), down.passes()), (95.0, 4));
    let mut one = trainer(80.0, 80.0, 5.0, 2);
    one.at_target = 3;
    assert_eq!(one.passes(), 3);
}

#[test]
fn spec_exp_021_ac4_trainer_export_renders_each_pass_at_its_speed() {
    let t = trainer(60.0, 70.0, 5.0, 2);
    let mut l = LoopExport::new(region(), 1);
    l.trainer = Some(t);
    let r = run(1.0, l); // Settings::speed is replaced by the trainer's.
    let want: f64 = (0..6).map(|k| 1.0 / t.speed_for_pass(k).ratio()).sum();
    // The step lands within one stretcher latency of the wrap (about 30 ms at most).
    assert!(
        (secs(&r) - want).abs() < 0.04,
        "length {} vs {want}",
        secs(&r)
    );
    let on = onsets(&r);
    assert_eq!(on.len(), 24, "four clicks a pass");
    // Click spacing inside each pass is 0.25 s at that pass's speed.
    for k in 0..6usize {
        let spacing = 0.25 / t.speed_for_pass(k as u32).ratio();
        for i in 0..3 {
            let d = on[4 * k + i + 1] - on[4 * k + i];
            assert!((d - spacing).abs() < 0.008, "pass {k}: {d} vs {spacing}");
        }
    }
}

#[test]
fn spec_exp_021_ac4_a_big_speed_change_lands_on_the_wrap() {
    // 50 -> 100 % in 25-point steps: the speed change at each wrap is large, so a wrap seen
    // only after a whole chunk would leave the rest of that chunk at the old speed.
    let t = trainer(50.0, 100.0, 25.0, 1);
    let mut l = LoopExport::new(region(), 1);
    l.trainer = Some(t);
    let r = run(1.0, l);
    let want: f64 = (0..t.passes())
        .map(|k| 1.0 / t.speed_for_pass(k).ratio())
        .sum();
    assert!(
        (secs(&r) - want).abs() < 0.07, // measured -0.05 s: stretcher look-ahead at 2x
        "length {} vs {want}",
        secs(&r)
    );
}

#[test]
fn spec_loop_002_the_exported_wraps_have_no_click() {
    // A 1 kHz sine whose A and B fall at non-zero phases (A at 0.50013 s, B at 1.50047 s).
    let tone = lento_testkit::signal::sine(SR, 2.0, 1000.0, 0.5);
    let pcm = pcm_of(&interleave(&[&tone, &tone]), "loop-export-seam");
    let (a, b) = (0.500_13, 1.500_47);
    let reg = LoopRegion::new(Time::from_secs(a), Time::from_secs(b), Time::from_secs(2.0)).value;
    for pct in [100.0, 150.0] {
        let s = Settings {
            speed: Speed::from_percent(pct).value,
            loop_export: Some(LoopExport::new(reg, 5)),
            ..Settings::default()
        };
        let r = render(&pcm, &s, &AtomicBool::new(false), &mut |_| {}).unwrap();
        let left: Vec<f32> = r.samples.iter().step_by(2).copied().collect();
        let period = ((b - a) / (pct / 100.0) * f64::from(SR)).round() as usize;
        lento_testkit::seam::assert_no_seam_clicks(&left, SR, period, period, 4);
    }
}

#[test]
fn a_trainer_ramp_over_999_passes_is_refused() {
    // 50 points in 0.1 steps every 99 passes is far over the cap: passes() says so.
    let t = trainer(50.0, 100.0, 0.1, 99);
    assert!(t.passes() > MAX_PASSES);
    let c = bpm_click_track(SR, 2.0, 240.0, 0, 0.8);
    let pcm = pcm_of(&interleave(&[&c, &c]), "loop-export-trainer-cap");
    let mut l = LoopExport::new(region(), 1);
    l.trainer = Some(t);
    let s = Settings {
        loop_export: Some(l),
        ..Settings::default()
    };
    assert!(render(&pcm, &s, &AtomicBool::new(false), &mut |_| {}).is_err());
}

#[test]
fn pre_roll_plays_under_the_count_in_so_the_count_in_adds_count_times_beat_minus_pre_roll() {
    let mut l = LoopExport::new(region(), 2);
    l.pre_roll = 0.25;
    near(secs(&run(1.0, l)), 0.25 + 2.0, "pre-roll only");
    l.beat_secs = Some(0.25);
    l.count_in = 2;
    // 2 beats x 0.25 s - 0.25 s of pre-roll = +0.25 s.
    near(
        secs(&run(1.0, l)),
        0.25 + 2.0 + 0.25,
        "pre-roll and count-in",
    );
}
