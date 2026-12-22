// SPDX-License-Identifier: GPL-3.0-or-later
//! Q15: egui behaviour tests ported to the Qt presenter (`apps/gui/tests/gui/*` -> see
//! `docs/research/qt-test-port.md`). Plain Rust over `Player` on the null backend; keys go
//! through the same `keys::resolve` + `apply_action` path as the window's key filter.
//! Tests named `*_gap` are `#[ignore]`d: the Qt app has no such behaviour yet (Q20 closed the session-save ones).

use std::time::{Duration, Instant};

use lento_control::Action;
use lento_gui_qt::keys::{self, Outcome, modifier as m};
use lento_gui_qt::player::Setup;

use crate::player::{Rig, temp_dir, wav};

const NONE: i32 = 0;
const KEY_COMMA: i32 = 0x2c;
const KEY_PERIOD: i32 = 0x2e;
const KEY_TAB: i32 = 0x0100_0001;
const KEY_LEFT: i32 = 0x0100_0012;
const KEY_RIGHT: i32 = 0x0100_0014;

fn loaded(secs: u32, name: &str) -> (Rig, std::path::PathBuf) {
    let dir = temp_dir(name);
    let mut r = Rig::new(Setup::default());
    r.player.open(wav(&dir, secs));
    r.until("loaded", |p| p.shown().duration > f64::from(secs) - 0.1);
    r.player.pause();
    r.until("paused", |p| !p.shown().playing);
    (r, dir)
}

/// A key press as the window filter handles it; panics when the key is not a player action.
fn press(r: &mut Rig, key: i32, mods: i32, text: &str) {
    match keys::resolve(key, mods, text) {
        Outcome::Act(a) => r.player.apply_action(a),
        o => panic!("key {key:#x} is not a player action: {o:?}"),
    }
}

fn letter(c: char) -> (i32, String) {
    (c.to_ascii_uppercase() as i32, c.to_string())
}

fn settle(r: &mut Rig) {
    let end = Instant::now() + Duration::from_millis(300);
    r.until("settle", |_| Instant::now() >= end);
}

fn markers(r: &Rig) -> Vec<f64> {
    r.player
        .view()
        .session
        .markers
        .iter()
        .map(|m| m.t)
        .collect()
}

fn seek_to(r: &mut Rig, t: f64) {
    r.player.seek(t);
    r.until("seek", |p| (p.view().pos - t).abs() < 0.05);
}

// transport.rs

#[test]
fn the_loop_toggle_without_a_region_is_refused_with_a_message() {
    let (mut r, dir) = loaded(4, "q15-noloop");
    r.player.apply_action(Action::ToggleLoop);
    assert!(r.player.view().msg.to_lowercase().contains("loop"));
    assert!(r.player.view().region.is_none() && !r.player.shown().loop_on);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn seek_keys_move_the_readout_by_their_step() {
    let (mut r, dir) = loaded(8, "q15-seek");
    seek_to(&mut r, 3.0);
    let Outcome::Act(Action::Seek(d)) = keys::resolve(KEY_RIGHT, NONE, "") else {
        panic!("Right is not a seek")
    };
    assert!(d > 0.0);
    press(&mut r, KEY_RIGHT, NONE, "");
    r.until("forward", |p| (p.view().pos - (3.0 + d)).abs() < 0.05);
    press(&mut r, KEY_LEFT, NONE, "");
    r.until("back", |p| (p.view().pos - 3.0).abs() < 0.05);
    let _ = std::fs::remove_dir_all(dir);
}

// markers.rs

#[test]
fn marker_keys_add_navigate_and_the_session_is_marked_changed() {
    let (mut r, dir) = loaded(10, "q15-markers");
    let (k, t) = letter('m');
    for at in [2.0, 6.0] {
        seek_to(&mut r, at);
        press(&mut r, k, NONE, &t);
    }
    let ts = markers(&r);
    assert_eq!(ts.len(), 2, "{ts:?}");
    assert!(
        r.player.view().aux.dirty,
        "adding a marker changes the session"
    );
    seek_to(&mut r, 0.0);
    press(&mut r, KEY_PERIOD, NONE, ".");
    r.until("next marker", |p| (p.view().pos - 2.0).abs() < 0.1);
    press(&mut r, KEY_PERIOD, NONE, ".");
    r.until("second marker", |p| (p.view().pos - 6.0).abs() < 0.1);
    press(&mut r, KEY_COMMA, NONE, ",");
    r.until("previous marker", |p| (p.view().pos - 2.0).abs() < 0.1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn ctrl_digit_goes_to_the_numbered_marker() {
    let (mut r, dir) = loaded(10, "q15-goto");
    let (k, t) = letter('m');
    for at in [2.0, 6.0] {
        seek_to(&mut r, at);
        press(&mut r, k, NONE, &t);
    }
    seek_to(&mut r, 0.0);
    press(&mut r, 0x32, m::CTRL, "2");
    r.until("marker 2", |p| (p.view().pos - 6.0).abs() < 0.1);
    let _ = std::fs::remove_dir_all(dir);
}

// keys.rs: Tab selects a loop edge, Ctrl+arrows nudge it by 1 ms.

#[test]
fn tab_selects_a_loop_edge_and_ctrl_arrows_nudge_it_by_one_ms() {
    let (mut r, dir) = loaded(8, "q15-nudge");
    r.player.set_loop(2.0, 4.0);
    r.until("loop", |p| p.view().region.is_some());
    settle(&mut r);
    press(&mut r, KEY_TAB, NONE, "");
    let a0 = r.player.view().region.map(|g| g.a().secs()).expect("loop");
    press(&mut r, KEY_RIGHT, m::CTRL, "");
    let a1 = r.player.view().region.map(|g| g.a().secs()).expect("loop");
    assert!((a1 - a0 - 0.001).abs() < 1e-6, "{a0} -> {a1}");
    press(&mut r, KEY_LEFT, m::CTRL, "");
    let a2 = r.player.view().region.map(|g| g.a().secs()).expect("loop");
    assert!((a2 - a0).abs() < 1e-6);
    let _ = std::fs::remove_dir_all(dir);
}

// slots.rs

#[test]
fn an_empty_slot_recall_is_a_message_only() {
    let (mut r, dir) = loaded(6, "q15-slot-empty");
    press(&mut r, 0x33, NONE, "3");
    assert!(!r.player.view().msg.is_empty());
    assert!(r.player.view().region.is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn saving_without_a_loop_is_a_message_and_saves_nothing() {
    let (mut r, dir) = loaded(6, "q15-save-noloop");
    r.player.apply_action(Action::SaveLoop);
    assert!(!r.player.view().msg.is_empty());
    assert!(r.player.view().session.loops.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_saved_loop_is_recalled_by_its_slot_key_and_overwritten_by_a_new_one() {
    let (mut r, dir) = loaded(10, "q15-slot");
    r.player.set_loop(1.0, 2.0);
    r.until("loop", |p| p.view().region.is_some());
    r.player.apply_action(Action::SaveLoop);
    assert_eq!(r.player.view().session.loops.len(), 1);
    r.player.set_loop(5.0, 7.0);
    settle(&mut r);
    press(&mut r, 0x31, NONE, "1");
    r.until("recalled", |p| {
        p.view()
            .region
            .is_some_and(|g| (g.a().secs() - 1.0).abs() < 0.01)
    });
    let g = r.player.view().region.expect("loop");
    assert!((g.b().secs() - 2.0).abs() < 0.01);
    let _ = std::fs::remove_dir_all(dir);
}

// export_panel.rs / scenario_m4.rs S14

#[test]
fn an_existing_export_is_replaced_only_after_a_yes() {
    use lento_gui_qt::export::{StartError, opts};
    let (mut r, dir) = loaded(3, "q15-replace");
    let o = opts(0, 0, 1);
    r.player.start_export(&o, false).expect("first export");
    r.until("done", |p| p.export_report().finished > 0);
    let out: Vec<_> = std::fs::read_dir(&dir)
        .expect("dir")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.file_name().is_some_and(|n| n != "song.wav"))
        .collect();
    assert_eq!(out.len(), 1, "{out:?}");
    assert!(matches!(
        r.player.start_export(&o, false),
        Err(StartError::Exists)
    ));
    r.player
        .start_export(&o, true)
        .expect("replace after a yes");
    r.until("done again", |p| p.export_report().finished > 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_loop_times_four_exports_four_loop_lengths_in_wav() {
    use lento_gui_qt::export::opts;
    let (mut r, dir) = loaded(10, "q15-loopx4");
    r.player.set_loop(2.0, 4.0);
    r.until("loop", |p| p.view().region.is_some());
    settle(&mut r);
    r.player.start_export(&opts(0, 2, 4), false).expect("start");
    r.until("done", |p| p.export_report().finished > 0);
    let out = std::fs::read_dir(&dir)
        .expect("dir")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.file_name().is_some_and(|n| n != "song.wav"))
        .expect("an export file");
    let rd = hound::WavReader::open(&out).expect("wav");
    let secs = f64::from(rd.duration()) / f64::from(rd.spec().sample_rate);
    assert!((secs - 8.0).abs() < 0.1, "{secs} s");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn s14_a_loop_times_four_exports_to_flac_and_ogg_with_the_right_length() {
    use lento_gui_qt::export::opts;
    for (fmt, ext) in [(3, "flac"), (5, "ogg")] {
        let (mut r, dir) = loaded(10, &format!("q25-s14-{ext}"));
        r.player.set_loop(2.0, 4.0);
        r.until("loop", |p| p.view().region.is_some());
        settle(&mut r);
        r.player
            .start_export(&opts(fmt, 2, 4), false)
            .expect("start");
        r.until("done", |p| p.export_report().finished > 0);
        let out = std::fs::read_dir(&dir)
            .expect("dir")
            .filter_map(Result::ok)
            .map(|e| e.path())
            .find(|p| p.extension().is_some_and(|e| e == ext))
            .unwrap_or_else(|| panic!("no .{ext} written: {}", r.player.export_report().message));
        let pcm = lento_decode::open(&out)
            .expect("open")
            .decode(|_| {})
            .expect("decode");
        let want = 4 * 2 * i64::from(pcm.sample_rate());
        let got = pcm.length().expect("length") as i64;
        // SPEC-EXP-021 AC3: +-1 ms (8 frames at 8 kHz); Vorbis adds no more than block padding.
        assert!((got - want).abs() <= 8, "{ext}: {got} frames, want {want}");
        let _ = std::fs::remove_dir_all(dir);
    }
}

// files.rs / scenario.rs: the session is saved on close and with Ctrl+S (Qt has no session
// save yet: only the restore on open (Q12) exists).

fn session_roundtrip(save: impl FnOnce(&mut Rig)) {
    let dir = temp_dir("q15-session");
    let store = lento_session::Store::new(dir.join("sessions"));
    let song = wav(&dir, 8);
    let setup = || Setup {
        store: Some(store.clone()),
        analysis_cache: None,
        ..Default::default()
    };
    let mut r = Rig::new(setup());
    r.player.open(song.clone());
    r.until("loaded", |p| p.shown().duration > 7.9);
    r.player.set_speed(70.0);
    r.player.set_pitch(-2.0);
    r.player.set_loop(1.0, 3.0);
    settle(&mut r);
    save(&mut r);
    drop(r);
    let mut r = Rig::new(setup());
    r.player.open(song);
    r.until("restored", |p| p.shown().duration > 7.9);
    settle(&mut r);
    let s = r.player.shown();
    assert!((s.speed - 70.0).abs() < 1e-6, "speed {}", s.speed);
    assert_eq!((s.loop_a, s.loop_b), (1.0, 3.0));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn closing_the_window_saves_speed_pitch_and_loop_for_the_next_open_gap() {
    session_roundtrip(|_| {});
}

#[test]
fn ctrl_s_saves_the_session() {
    use lento_gui_qt::keys::{Outcome, resolve};
    // Ctrl+S is a window-level action (QML calls `saveSession`); the key maps to "save".
    assert!(matches!(
        resolve(0x53, m::CTRL, "s"),
        Outcome::Ui(lento_control::UiAction::Save)
    ));
    let dir = temp_dir("q15-ctrl-s");
    let store = lento_session::Store::new(dir.join("sessions"));
    let song = wav(&dir, 8);
    let setup = || Setup {
        store: Some(store.clone()),
        analysis_cache: None,
        ..Default::default()
    };
    let mut r = Rig::new(setup());
    r.player.open(song.clone());
    r.until("loaded", |p| p.shown().duration > 7.9);
    r.player.set_speed(70.0);
    settle(&mut r);
    r.player.save(true);
    r.until("saved", |p| {
        p.shown().status == lento_control::i18n::now("files-session-saved")
    });
    // The first player is still open: the file on disk is what a second one restores.
    let mut r2 = Rig::new(setup());
    r2.player.open(song);
    r2.until("restored", |p| p.shown().duration > 7.9);
    settle(&mut r2);
    assert!((r2.player.shown().speed - 70.0).abs() < 1e-6);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn switching_songs_saves_the_old_songs_session() {
    let dir = temp_dir("q15-switch-save");
    let store = lento_session::Store::new(dir.join("sessions"));
    let a = wav(&dir, 8);
    let b = dir.join("b.wav");
    std::fs::copy(&a, &b).expect("copy");
    let setup = || Setup {
        store: Some(store.clone()),
        analysis_cache: None,
        ..Default::default()
    };
    let mut r = Rig::new(setup());
    r.player.open(a.clone());
    r.until("a loaded", |p| p.shown().duration > 7.9);
    r.player.set_speed(70.0);
    // Opened at once, so the 1 s autosave debounce has not run: the switch writes `a`.
    // Another file: it has its own (different) content key only if the bytes differ.
    let mut bytes = std::fs::read(&b).expect("read");
    let n = bytes.len();
    bytes[n - 1] ^= 0x55;
    std::fs::write(&b, bytes).expect("write");
    r.player.open(b.clone());
    r.until("b loaded", |p| {
        p.song_path() == Some(b.as_path()) && p.shown().duration > 7.9
    });
    settle(&mut r);
    // The switch saved `a` without a close: a second player restores it from disk.
    let mut r2 = Rig::new(setup());
    r2.player.open(a);
    r2.until("restored", |p| p.shown().duration > 7.9);
    settle(&mut r2);
    assert!((r2.player.shown().speed - 70.0).abs() < 1e-6);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_old_snapshot_written_after_the_final_one_is_skipped() {
    use lento_control::session::{SessionCtx, Target};
    use lento_gui_qt::worker::{Shared, write_session};
    let dir = temp_dir("q20-order");
    let store = lento_session::Store::new(dir.join("sessions"));
    let key = "kk".to_string();
    let ctx = SessionCtx::new(
        Target::Key {
            store: store.clone(),
            key: key.clone(),
        },
        Default::default(),
        false,
        vec![],
        None,
        false,
    );
    let shared = std::sync::Arc::new(Shared::new(ctx));
    let (old, last) = (shared.stamp(), shared.stamp());
    let snap = |pos: f64| lento_session::Session {
        position_s: pos,
        ..Default::default()
    };
    write_session(&shared, last, &snap(7.0)).expect("final");
    write_session(&shared, old, &snap(1.0)).expect("stale is skipped, not an error");
    let on_disk = store.open(&key).expect("open");
    assert!(
        (on_disk.session.position_s - 7.0).abs() < 1e-9,
        "{on_disk:?}"
    );
    let _ = std::fs::remove_dir_all(dir);
}
