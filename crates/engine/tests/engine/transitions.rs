// SPDX-License-Identifier: GPL-3.0-or-later
//! The state machine, table-driven: every transport command in every state, accepted or
//! rejected, with no audio (`SPEC-PLAY-010`, `SPEC-PLAY-011`).
#![allow(clippy::unwrap_used)]
// Holding the engine in `Loading` needs a FIFO.
#![cfg(unix)]

use crate::common;

use common::{Harness, song};
use lento_engine::{Command, PlayState};
use lento_types::{Quality, Time};

/// A fresh engine in state `s`. Playing and Paused last started at 3 s and have the
/// playhead at 4 s, so `Stop` visibly returns to the last start point.
fn engine_in(s: PlayState) -> Harness {
    let mut h = Harness::new();
    match s {
        PlayState::Empty => {}
        PlayState::Loading => {
            let fifo = h.fifo();
            h.run(Command::Load { path: fifo }, 2);
        }
        PlayState::Error => {
            let path = "/nonexistent/lento-test.wav".into();
            h.run(Command::Load { path }, 4);
        }
        PlayState::Ready | PlayState::Playing | PlayState::Paused => {
            h.load_song();
            if s != PlayState::Ready {
                h.run(seek(3.0), 1);
                h.run(Command::Play, 1);
                h.run(seek(4.0), 1);
            }
            if s == PlayState::Paused {
                h.run(Command::Pause, 1);
            }
        }
    }
    h.wait_state(s);
    h
}

fn seek(secs: f64) -> Command {
    Command::Seek {
        pos: Time::from_secs(secs),
    }
}

/// Every transport command in every state: the events it gives and the state after. A
/// rejected command must change nothing, so the rejected rows of one state share an engine
/// (each later row also checks that the earlier rejections left it in that state).
#[test]
fn transport_commands_in_every_state() {
    use PlayState::*;
    let nudge = || Command::Nudge { delta: 2.0 };
    #[rustfmt::skip]
    let table: &[(PlayState, Command, &[&str], PlayState)] = &[
        (Empty, Command::Unload, &["Rejected unload"], Empty),
        (Empty, Command::Play, &["Rejected play"], Empty),
        (Empty, Command::Pause, &["Rejected pause"], Empty),
        (Empty, Command::Stop, &["Rejected stop"], Empty),
        (Empty, Command::TogglePlay, &["Rejected toggle-play"], Empty),
        (Empty, seek(5.0), &["Rejected seek"], Empty),
        (Empty, nudge(), &["Rejected nudge"], Empty),

        (Loading, Command::Unload, &["Empty"], Empty),
        (Loading, Command::Play, &["Rejected play"], Loading),
        (Loading, Command::Pause, &["Rejected pause"], Loading),
        (Loading, Command::Stop, &["Rejected stop"], Loading),
        (Loading, Command::TogglePlay, &["Rejected toggle-play"], Loading),
        (Loading, seek(5.0), &["Rejected seek"], Loading),
        (Loading, nudge(), &["Rejected nudge"], Loading),

        (Ready, Command::Unload, &["Empty"], Empty),
        (Ready, Command::Play, &["Playing"], Playing),
        (Ready, Command::Pause, &["Rejected pause"], Ready),
        (Ready, Command::Stop, &["Rejected stop"], Ready),
        (Ready, Command::TogglePlay, &["Playing"], Playing),
        (Ready, seek(5.0), &["Position 0:05.000"], Ready),
        (Ready, nudge(), &["Position 0:02.000"], Ready),

        (Playing, Command::Unload, &["Empty"], Empty),
        (Playing, Command::Play, &["Rejected play"], Playing),
        (Playing, Command::Pause, &["Paused"], Paused),
        (Playing, Command::Stop, &["Position 0:03.000", "Ready"], Ready),
        (Playing, Command::TogglePlay, &["Paused"], Paused),
        (Playing, seek(5.0), &["Position 0:05.000"], Playing),
        (Playing, nudge(), &["Position 0:06.000"], Playing),

        (Paused, Command::Unload, &["Empty"], Empty),
        (Paused, Command::Play, &["Playing"], Playing),
        (Paused, Command::Pause, &["Rejected pause"], Paused),
        (Paused, Command::Stop, &["Position 0:03.000", "Ready"], Ready),
        (Paused, Command::TogglePlay, &["Playing"], Playing),
        (Paused, seek(5.0), &["Position 0:05.000"], Paused),
        (Paused, nudge(), &["Position 0:06.000"], Paused),

        (Error, Command::Unload, &["Empty"], Empty),
        (Error, Command::Play, &["Rejected play"], Error),
        (Error, Command::Pause, &["Rejected pause"], Error),
        (Error, Command::Stop, &["Rejected stop"], Error),
        (Error, Command::TogglePlay, &["Rejected toggle-play"], Error),
        (Error, seek(5.0), &["Rejected seek"], Error),
        (Error, nudge(), &["Rejected nudge"], Error),
    ];
    if song().is_none() {
        return;
    }
    let mut shared: Option<(PlayState, Harness)> = None;
    for (from, cmd, want, to) in table {
        let fresh;
        let h = if want[0].starts_with("Rejected") {
            if shared.as_ref().is_none_or(|(s, _)| s != from) {
                shared = Some((*from, engine_in(*from)));
            }
            &shared.as_ref().unwrap().1
        } else {
            fresh = engine_in(*from);
            &fresh
        };
        assert_eq!(h.state(), *from, "{from:?} before {cmd:?}");
        let got = h.run(cmd.clone(), want.len());
        assert_eq!(got, *want, "{from:?} + {cmd:?}");
        h.wait_state(*to);
    }
}

/// `Load` is accepted in every state. A loaded song stays current until the new one
/// opens; a new song always starts `Ready`.
#[test]
fn load_from_every_state() {
    let Some(path) = song() else { return };
    for from in PlayState::ALL {
        let h = engine_in(from);
        let got = h.run_until(Command::Load { path: path.clone() }, "Ready");
        let mut want = vec!["LoadStarted"];
        if matches!(from, PlayState::Empty | PlayState::Error) {
            want.push("Loading");
        }
        want.extend(["Loaded", "Position 0:00.000", "Ready"]);
        assert_eq!(got, want, "load from {from:?}");
        let snap = h.engine.snapshot();
        assert_eq!(snap.position, Time::ZERO);
        assert!(!snap.loading);
    }
}

/// Parameter commands are accepted and echoed in every state (`SPEC-PLAY-020` AC1).
#[test]
fn params_accepted_in_every_state() {
    if song().is_none() {
        return;
    }
    for from in PlayState::ALL {
        let h = engine_in(from);
        for cmd in [
            Command::SetSpeed(0.5),
            Command::SetPitch {
                semitones: -2,
                cents: 15,
            },
            Command::SetVolume(-6.0),
            Command::SetQuality(Quality::Fast),
            Command::SetBypass(true),
        ] {
            assert_eq!(h.run(cmd.clone(), 1), ["Params"], "{from:?} + {cmd:?}");
        }
        let p = h.engine.snapshot().params;
        assert_eq!(p.speed.percent(), 50.0);
        assert_eq!(p.pitch.total_cents(), -185);
        assert_eq!(
            (p.volume_db, p.quality, p.bypass),
            (-6.0, Quality::Fast, true)
        );
        assert_eq!(h.state(), from, "params change no state");
    }
}

/// Seeks clamp to the song (`SPEC-PLAY-011` AC4); play after pause resumes at the
/// playhead (`SPEC-PLAY-010` AC1).
#[test]
fn seek_clamps_and_pause_keeps_the_playhead() {
    if song().is_none() {
        return;
    }
    let h = engine_in(PlayState::Ready);
    assert_eq!(h.run(seek(1000.0), 1), ["Position 0:10.000"]);
    assert_eq!(h.run(seek(-5.0), 1), ["Position 0:00.000"]);
    assert_eq!(
        h.run(Command::Nudge { delta: -2.0 }, 1),
        ["Position 0:00.000"]
    );
    h.run(seek(7.25), 1);
    h.run(Command::Play, 1);
    h.run(Command::Pause, 1);
    h.run(Command::Play, 1);
    assert_eq!(h.engine.snapshot().position, Time::from_secs(7.25));
}
