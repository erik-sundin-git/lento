// SPDX-License-Identifier: GPL-3.0-or-later
//! Synthetic snapshot feeds for `PlayheadEstimator` (`SPEC-PLAY-012`, `SPEC-GUI-002` AC6).

use super::*;
use PlayState::{Paused, Playing};

fn ms(t0: Instant, n: u64) -> Instant {
    t0 + Duration::from_millis(n)
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// Playing from `pos` at `speed`, fed once at t0.
fn playing(pos: f64, speed: f64) -> (PlayheadEstimator, Instant) {
    let t0 = Instant::now();
    let mut e = PlayheadEstimator::new(t0);
    e.feed(pos, Playing, speed, None, t0);
    (e, t0)
}

#[test]
fn extrapolates_at_the_speed() {
    let (mut e, t0) = playing(10.0, 0.5);
    assert!(close(e.at(ms(t0, 1000)), 10.5));
    // A consistent snapshot changes nothing.
    e.feed(10.25, Playing, 0.5, None, ms(t0, 500));
    assert!(close(e.at(ms(t0, 1000)), 10.5));
}

#[test]
fn snaps_on_a_jump_of_more_than_50_ms() {
    let (mut e, t0) = playing(10.0, 1.0);
    e.feed(20.0, Playing, 1.0, None, ms(t0, 100));
    assert!(close(e.at(ms(t0, 100)), 20.0), "a seek shows at once");
    e.feed(5.0, Playing, 1.0, None, ms(t0, 200));
    assert!(close(e.at(ms(t0, 200)), 5.0), "also backwards");
}

#[test]
fn small_disagreements_never_move_the_line_back() {
    let (mut e, t0) = playing(10.0, 1.0);
    let mut last = 0.0;
    for i in 1..200u64 {
        let now = ms(t0, i * 10);
        // Snapshots 0..30 ms old (always less than 50 ms off).
        let stale = 0.030 * ((i * 7) % 4) as f64 / 3.0;
        e.feed(10.0 + i as f64 * 0.01 - stale, Playing, 1.0, None, now);
        let p = e.at(now);
        assert!(p >= last, "went back at {i}: {p} < {last}");
        last = p;
    }
    assert!((last - 11.99).abs() < 0.03, "stays near the truth: {last}");
}

#[test]
fn loop_wrap_snaps_and_b_clamps() {
    let t0 = Instant::now();
    let mut e = PlayheadEstimator::new(t0);
    let region = Some((4.0, 8.0));
    e.feed(7.9, Playing, 1.0, region, t0);
    assert!(
        close(e.at(ms(t0, 500)), 8.0),
        "never past B before the wrap is reported"
    );
    e.wrapped(ms(t0, 500));
    assert!(
        close(e.at(ms(t0, 500)), 4.0),
        "back at A as the event arrives"
    );
    // Pre-roll: the snapshot says 2.5 s although the loop starts at 4 s.
    e.feed(2.5, Playing, 1.0, region, ms(t0, 510));
    assert!(close(e.at(ms(t0, 510)), 2.5));
}

#[test]
fn pause_holds_and_resume_continues() {
    let (mut e, t0) = playing(3.0, 1.0);
    e.feed(3.2, Paused, 1.0, None, ms(t0, 200));
    assert!(close(e.at(ms(t0, 900)), 3.2));
    e.feed(3.2, Playing, 1.0, None, ms(t0, 1000));
    assert!(close(e.at(ms(t0, 1100)), 3.3));
}

#[test]
fn a_gap_rest_holds_the_line() {
    let (mut e, t0) = playing(8.0, 1.0);
    // The engine position stops at 8.1 (rest) while frames keep coming.
    e.feed(8.1, Playing, 1.0, None, ms(t0, 100));
    for i in 1..=20u64 {
        e.feed(8.1, Playing, 1.0, None, ms(t0, 100 + i * 16));
    }
    let held = e.at(ms(t0, 500));
    assert!(held <= 8.1 + 0.05, "extrapolation stopped: {held}");
    assert!(close(e.at(ms(t0, 900)), held), "holds");
    // The song goes on: the line follows without jumping back.
    e.feed(8.1, Playing, 1.0, None, ms(t0, 1000));
    e.feed(8.116, Playing, 1.0, None, ms(t0, 1016));
    assert!(e.at(ms(t0, 1032)) >= held);
}

#[test]
fn a_speed_change_is_used_from_the_next_feed() {
    let (mut e, t0) = playing(0.0, 1.0);
    e.feed(1.0, Playing, 0.5, None, ms(t0, 1000));
    assert!(close(e.at(ms(t0, 3000)), 2.0));
}

#[test]
fn offset_is_clamped_and_subtracted_while_playing() {
    let (mut e, t0) = playing(10.0, 1.0);
    e.set_offset_ms(120);
    assert!(close(e.at(ms(t0, 1000)), 10.88));
    e.set_offset_ms(9999);
    assert_eq!(e.offset_ms(), 500);
    e.set_offset_ms(-9999);
    assert_eq!(e.offset_ms(), -500);
    assert!(close(e.at(ms(t0, 1000)), 11.5));
    let mut z = PlayheadEstimator::new(t0);
    z.feed(0.1, Playing, 1.0, None, t0);
    z.set_offset_ms(500);
    assert_eq!(z.at(t0), 0.0, "never before the start");
}

#[test]
fn offset_change_may_step_back_once_but_not_stall() {
    let (mut e, t0) = playing(10.0, 1.0);
    let before = e.at(ms(t0, 1000));
    e.set_offset_ms(-200);
    assert!(e.at(ms(t0, 1000)) > before);
    e.set_offset_ms(200);
    assert!(e.at(ms(t0, 1000)) < before);
}

#[test]
fn offset_applies_when_paused_too() {
    let t0 = Instant::now();
    let mut e = PlayheadEstimator::new(t0);
    e.set_offset_ms(200);
    e.feed(10.0, Playing, 1.0, None, t0);
    let playing_line = e.at(t0);
    e.feed(10.0, Paused, 1.0, None, t0);
    assert!(
        close(e.at(t0), playing_line),
        "play/pause must not move the line"
    );
}

#[test]
fn offset_never_draws_outside_the_loop() {
    let t0 = Instant::now();
    let mut e = PlayheadEstimator::new(t0);
    e.set_offset_ms(-500);
    e.feed(14.9, Playing, 1.0, Some((10.0, 15.0)), t0);
    assert!(e.at(ms(t0, 50)) <= 15.0, "not past B");
    let mut w = PlayheadEstimator::new(t0);
    w.set_offset_ms(500);
    w.feed(10.1, Playing, 1.0, Some((10.0, 15.0)), t0);
    assert!(w.at(t0) >= 10.0, "not before A");
    // A pre-roll before A is still shown.
    let mut p = PlayheadEstimator::new(t0);
    p.feed(8.0, Playing, 1.0, Some((10.0, 15.0)), t0);
    assert!(close(p.at(t0), 8.0));
}

#[test]
fn non_finite_input_does_not_jump_to_the_start() {
    let (mut e, t0) = playing(10.0, 1.0);
    let before = e.at(ms(t0, 100));
    e.feed(f64::NAN, Playing, 1.0, None, ms(t0, 200));
    assert!(e.at(ms(t0, 300)) >= before);
    assert!(close(e.at(ms(t0, 1000)), 11.0), "still extrapolating");
}
