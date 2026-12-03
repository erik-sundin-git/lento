// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)]
//! M4-25: rewind on stop (PLAY-010 AC3), start delay and loop count (LOOP-013), formant
//! (PLAY-030 AC6) and "gap equals loop length" (LOOP-011 AC1) as shared view behaviour.

use lento_control::mix::MixAction;
use lento_control::train::Flags;
use lento_control::{Action, View, new_view, plan};
use lento_engine::{Command, GapLen};
use lento_session::Session;
use lento_types::{Pitch, Speed};

fn view() -> View {
    new_view(Session::default(), Speed::NORMAL, Pitch::ZERO)
}

fn has(cmds: &[Command], f: impl Fn(&Command) -> bool) -> bool {
    cmds.iter().any(f)
}

#[test]
fn rewind_default_comes_from_the_config_and_the_song_wins() {
    let mut v = view();
    v.aux.mix.rewind_default = 3.0;
    assert!(matches!(v.rewind_command(), Command::SetRewindOnStop(s) if s == 3.0));
    assert!(has(
        &v.mix_commands(),
        |c| matches!(c, Command::SetRewindOnStop(s) if *s == 3.0)
    ));
    v.session.playback.rewind_on_stop_s = 1.5;
    assert!(matches!(v.rewind_command(), Command::SetRewindOnStop(s) if s == 1.5));
    v.session.playback.rewind_on_stop_s = 0.0;
    assert!(matches!(v.rewind_command(), Command::SetRewindOnStop(s) if s == 3.0));
}

#[test]
fn formant_toggles_into_the_session_and_the_open_commands() {
    let mut v = view();
    assert!(has(&v.mix_commands(), |c| matches!(
        c,
        Command::SetFormant(true)
    )));
    let p = plan(&mut v, Action::Mix(MixAction::ToggleFormant));
    assert_eq!(p.commands, vec![Command::SetFormant(false)]);
    assert!(!v.session.playback.formant);
    assert!(has(&v.mix_commands(), |c| matches!(
        c,
        Command::SetFormant(false)
    )));
}

#[test]
fn flags_set_rewind_formant_delay_and_loop_count() {
    let mut v = view();
    let f = Flags {
        rewind_on_stop: Some(2.0),
        start_delay: Some(3.0),
        loop_count: Some(4),
        formant: true,
        ..Default::default()
    };
    v.apply_flags(&f).unwrap();
    assert_eq!(v.session.playback.rewind_on_stop_s, 2.0);
    assert!(v.session.playback.formant);
    let c = v.practice_commands();
    assert!(has(
        &c,
        |c| matches!(c, Command::SetStartDelay(d) if *d == 3.0)
    ));
    assert!(has(&c, |c| matches!(c, Command::SetLoopCount(Some(4)))));
    v.set_practice("passes", "off").unwrap();
    v.set_practice("delay", "99").unwrap();
    let c = v.practice_commands();
    assert!(has(&c, |c| matches!(c, Command::SetLoopCount(None))));
    assert!(
        has(&c, |c| matches!(c, Command::SetStartDelay(d) if *d == 30.0)),
        "clamped to 30 s"
    );
}

#[test]
fn gap_equal_to_the_loop_follows_the_loop_and_the_speed() {
    let mut v = view();
    v.duration = 100.0;
    v.set_practice("gap", "loop").unwrap();
    assert!(v.sync_gap().is_none(), "no loop yet: nothing to send");
    v.set_region(10.0, 14.0);
    let Some(Command::SetGap(Some(GapLen::Seconds(s)))) = v.sync_gap() else {
        panic!("a loop gives a gap");
    };
    assert!((s - 4.0).abs() < 1e-9);
    assert!(v.sync_gap().is_none(), "sent once");
    v.set_region(10.0, 16.0);
    let Some(Command::SetGap(Some(GapLen::Seconds(s)))) = v.sync_gap() else {
        panic!("the loop changed");
    };
    assert!((s - 6.0).abs() < 1e-9);
    // A plain number goes back to seconds.
    v.set_practice("gap", "2").unwrap();
    assert!(v.sync_gap().is_none());
}

#[test]
fn gap_equal_to_the_loop_is_stored_in_the_session() {
    let mut v = view();
    v.set_practice("gap", "loop").unwrap();
    lento_control::session::sync(&mut v);
    assert_eq!(v.session.practice.gap_unit.as_deref(), Some("loop"));
    let pr = lento_control::train::Pr::from_session(&v.session);
    assert!(pr.gap_loop);
    v.set_practice("gap", "3").unwrap();
    lento_control::session::sync(&mut v);
    assert_eq!(v.session.practice.gap_unit, None);
    assert_eq!(v.session.practice.gap_s, 3.0);
}
