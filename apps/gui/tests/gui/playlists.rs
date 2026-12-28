// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)]
//! The playlist list in the sidebar (M4-20b; SPEC-SESS-025, SPEC-PLAY-010 AC4). The null
//! engine does not play, so a song end is fed to the playlist with `Nav::on_song_ended`
//! (the `Event::SongEnded` route is `control::apply`, tested in `lento-control`).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui::Modifiers;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use lento_control::Shell;
use lento_engine::{Engine, EngineConfig};
use lento_gui::App;
use lento_session::{Session, Store};

fn wav(dir: &Path, name: &str) -> PathBuf {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 8000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let p = dir.join(name);
    let mut w = hound::WavWriter::create(&p, spec).unwrap();
    // A different tone per name: the session key is a content hash (`fast_id`), and identical
    // files would share one session (track 3 then got track 2's speed, now and then).
    let period = 40 + i32::from(name.as_bytes()[0] % 32) * 2;
    for i in 0..8000 * 2 {
        w.write_sample(((i % period) - period / 2) as i16 * 100)
            .unwrap();
    }
    w.finalize().unwrap();
    p
}

fn harness(sessions: &Path) -> Harness<'static, App> {
    let (engine, rx) = Engine::new(EngineConfig::default()).expect("null engine");
    let mut app = App::new(&egui::Context::default(), engine, rx, None, None);
    app.set_session_dir(Some(sessions.to_path_buf()));
    app.set_shell(Shell {
        sidebar: true,
        ..Shell::default()
    });
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 720.0))
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run_steps(3);
    h
}

fn until(h: &mut Harness<'static, App>, what: &str, f: impl Fn(&App) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !f(h.state()) {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        h.run_steps(3);
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn names(h: &Harness<'static, App>) -> Vec<String> {
    let nav = &h.state().view().aux.nav;
    nav.list
        .tracks
        .iter()
        .map(|t| t.path.rsplit('/').next().unwrap().to_owned())
        .collect()
}

/// Three songs a, b, c in a playlist, `a` open.
fn scene() -> (tempfile::TempDir, Harness<'static, App>, Vec<PathBuf>) {
    let d = tempfile::tempdir().unwrap();
    let songs: Vec<_> = ["a.wav", "b.wav", "c.wav"]
        .iter()
        .map(|n| wav(d.path(), n))
        .collect();
    let mut h = harness(&d.path().join("sessions"));
    for s in &songs {
        h.state_mut().view_mut().aux.nav.add(s);
    }
    h.state().open_file(songs[0].clone());
    until(&mut h, "the first song", |a| {
        a.files().ready() && a.files().view().aux.nav.current == Some(0)
    });
    (d, h, songs)
}

#[test]
fn the_list_shows_the_tracks_and_reorders_with_keys() {
    let (_d, mut h, _) = scene();
    h.run_steps(3);
    assert_eq!(names(&h), ["a.wav", "b.wav", "c.wav"]);
    h.get_by_label("b.wav").focus();
    h.run_steps(3);
    h.key_press_modifiers(Modifiers::CTRL, egui::Key::ArrowDown);
    h.run_steps(3);
    assert_eq!(names(&h), ["a.wav", "c.wav", "b.wav"]);
    h.key_press_modifiers(Modifiers::SHIFT, egui::Key::ArrowUp);
    h.run_steps(3);
    h.key_press_modifiers(Modifiers::SHIFT, egui::Key::ArrowUp);
    h.run_steps(3);
    assert_eq!(names(&h), ["b.wav", "a.wav", "c.wav"]);
    // The playing song is still `a`, now second; pitch did not change.
    assert_eq!(h.state().view().aux.nav.current, Some(1));
    assert_eq!(h.state().view().pitch.cents(), 0);
}

#[test]
fn auto_advance_loads_the_next_track_with_its_own_session() {
    let (d, mut h, songs) = scene();
    let store = Store::new(d.path().join("sessions"));
    let key = lento_session::fast_id(&songs[1]).unwrap();
    let mut s = Session::default();
    s.playback.speed = 0.6;
    store.save_for(&songs[1], &key, &s).unwrap();
    h.state_mut().view_mut().aux.nav.on_song_ended();
    until(&mut h, "track 2 with its speed", |a| {
        a.files().view().aux.nav.current == Some(1)
            && (a.files().view().speed.ratio() - 0.6).abs() < 1e-6
    });
    // Track 3 has no session: the settings reset to the defaults.
    h.state_mut().view_mut().aux.nav.on_song_ended();
    until(&mut h, "track 3 with the defaults", |a| {
        a.files().view().aux.nav.current == Some(2)
            && (a.files().view().speed.ratio() - 1.0).abs() < 1e-6
    });
    // The end of the list stops (loop off); with "loop the playlist" it wraps.
    h.state_mut().view_mut().aux.nav.on_song_ended();
    h.run_steps(3);
    assert_eq!(h.state().view().aux.nav.current, Some(2));
    h.state_mut().view_mut().aux.nav.list.loop_playlist = true;
    h.state_mut().view_mut().aux.nav.on_song_ended();
    until(&mut h, "the wrap to track 1", |a| {
        a.files().view().aux.nav.current == Some(0)
    });
}

#[test]
fn ctrl_n_and_ctrl_p_step_through_the_list() {
    let (_d, mut h, _) = scene();
    h.key_press_modifiers(Modifiers::CTRL, egui::Key::N);
    until(&mut h, "track 2", |a| {
        a.files().view().aux.nav.current == Some(1)
    });
    h.key_press_modifiers(Modifiers::CTRL, egui::Key::P);
    until(&mut h, "track 1 again", |a| {
        a.files().view().aux.nav.current == Some(0)
    });
}

/// M4-20 backlog (G13): a focused text field keeps Ctrl+N and Ctrl+P.
#[test]
fn ctrl_n_and_ctrl_p_are_left_to_a_focused_text_field() {
    let (_d, mut h, _) = scene();
    h.state_mut().open_settings();
    h.run_steps(3);
    h.get_by_label("Device").click();
    h.run_steps(3);
    h.key_press_modifiers(Modifiers::CTRL, egui::Key::N);
    h.run_steps(5);
    assert_eq!(
        h.state().files().view().aux.nav.current,
        Some(0),
        "Ctrl+N must not step while the field has focus"
    );
}

#[test]
fn a_missing_track_is_greyed_skipped_and_removable() {
    let (d, mut h, _) = scene();
    let gone = d.path().join("gone.wav");
    h.state_mut().view_mut().aux.nav.add(&gone);
    h.state_mut().view_mut().aux.nav.reorder(3, 1);
    h.run_steps(3);
    assert!(h.get_by_label("gone.wav").accesskit_node().is_disabled());
    assert!(!h.get_by_label("b.wav").accesskit_node().is_disabled());
    h.state_mut().view_mut().aux.nav.on_song_ended();
    until(&mut h, "the skip to b", |a| {
        a.files().view().aux.nav.current == Some(2)
    });
    // (Rows below the fold are clicked through accesskit.)
    // The remove button of the second row.
    h.get_all_by_label("x").nth(1).unwrap().click_accesskit();
    h.run_steps(3);
    assert_eq!(names(&h), ["a.wav", "b.wav", "c.wav"]);
    assert_eq!(h.state().view().aux.nav.current, Some(1));
}

#[test]
fn clicking_a_row_plays_it_and_the_flags_toggle() {
    let (_d, mut h, _) = scene();
    h.get_by_label("c.wav").click_accesskit();
    until(&mut h, "track 3", |a| {
        a.files().view().aux.nav.current == Some(2)
    });
    assert!(h.state().view().aux.nav.list.auto_advance);
    h.get_by_label("Play the next track").click_accesskit();
    h.get_by_label("Loop the playlist").click_accesskit();
    h.run_steps(3);
    let l = &h.state().view().aux.nav.list;
    assert!(!l.auto_advance && l.loop_playlist);
}

#[test]
fn hiding_the_sidebar_gives_the_pitch_keys_back() {
    let (_d, mut h, _) = scene();
    h.get_by_label("b.wav").focus();
    h.run_steps(3);
    h.state_mut().set_shell(Shell::default());
    h.run_steps(6);
    h.key_press_modifiers(Modifiers::SHIFT, egui::Key::ArrowUp);
    h.run_steps(3);
    assert_eq!(h.state().view().pitch.cents(), 5);
}

#[test]
fn a_track_that_fails_to_open_is_marked_missing_and_skipped() {
    let (d, mut h, _) = scene();
    let bad = d.path().join("bad.wav");
    std::fs::write(&bad, b"not audio").unwrap();
    h.state_mut().view_mut().aux.nav.add(&bad);
    h.state_mut().view_mut().aux.nav.reorder(3, 1);
    h.state_mut().view_mut().aux.nav.on_song_ended();
    until(&mut h, "the skip past the bad file to b", |a| {
        a.files().view().aux.nav.current == Some(2)
    });
    assert!(h.state().view().aux.nav.list.tracks[1].missing);
}

#[test]
fn sidebar_buttons_are_add_song_and_open_playlist() {
    let d = tempfile::tempdir().unwrap();
    let h = harness(d.path());
    h.get_by_label("Add song…");
    h.get_by_label("Open playlist…");
    assert!(h.query_by_label("Add…").is_none());
    assert!(h.query_by_label("Import…").is_none());
}

#[test]
fn right_click_on_a_recent_file_adds_it_to_the_playlist() {
    let d = tempfile::tempdir().unwrap();
    let a = wav(d.path(), "a.wav");
    let sessions = d.path().join("sessions");
    // The song has a title (a tag, say): the Recent list shows it, and so must the playlist.
    lento_session::Store::new(&sessions)
        .touch_recent(&a, Some("Blue Moon"))
        .unwrap();
    let mut h = harness(&sessions);
    until(&mut h, "the recent list", |s| {
        !s.files().recent().is_empty()
    });
    h.run_steps(3);
    assert!(names(&h).is_empty());
    h.get_all_by_label("Blue Moon")
        .last()
        .unwrap()
        .click_secondary();
    h.run_steps(3);
    h.get_by_label("Add to playlist").click();
    h.run_steps(3);
    assert_eq!(names(&h), ["a.wav"]);
    // The row shows the title (the Recent list has one too), not the file name.
    assert_eq!(h.get_all_by_label("Blue Moon").count(), 2);
    assert!(h.query_by_label("a.wav").is_none());
}

/// `n` recent songs ("Song 1" the newest) in the sidebar, an empty playlist.
fn recents(n: usize) -> (tempfile::TempDir, Harness<'static, App>) {
    let d = tempfile::tempdir().unwrap();
    let sessions = d.path().join("sessions");
    let store = Store::new(&sessions);
    for i in (1..=n).rev() {
        let p = d.path().join(format!("{i}.wav"));
        std::fs::write(&p, b"x").unwrap();
        store.touch_recent(&p, Some(&format!("Song {i}"))).unwrap();
    }
    let mut h = harness(&sessions);
    until(&mut h, "the recent list", |s| s.files().recent().len() == n);
    h.run_steps(3);
    (d, h)
}

fn button(h: &mut Harness<'static, App>, pos: egui::Pos2, pressed: bool) {
    h.event(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(2);
}

/// Presses at `from` and moves to `to` in steps; the button stays down.
fn drag(h: &mut Harness<'static, App>, from: egui::Pos2, to: egui::Pos2) {
    h.event(egui::Event::PointerMoved(from));
    h.run_steps(2);
    button(h, from, true);
    for k in 1..=8 {
        h.event(egui::Event::PointerMoved(from.lerp(to, k as f32 / 8.0)));
        h.run_steps(1);
    }
}

/// The centre of the recent row `label` (the menu bar has no such label while closed).
fn row(h: &Harness<'static, App>, label: &str) -> egui::Pos2 {
    h.get_by_label(label).rect().center()
}

#[test]
fn dragging_a_recent_song_onto_the_playlist_adds_it() {
    let (_d, mut h) = recents(2);
    let (from, to) = (row(&h, "Song 2"), row(&h, "Playlists"));
    drag(&mut h, from, to);
    assert!(names(&h).is_empty(), "nothing is added before the release");
    button(&mut h, to, false);
    assert_eq!(names(&h), ["2.wav"]);
    // With its title, once, and the drag did not count as a click (which opens the song).
    assert_eq!(h.get_all_by_label("Song 2").count(), 2);
    h.run_steps(5);
    assert_eq!(names(&h), ["2.wav"]);
    assert_eq!(h.state().view().aux.nav.current, None);
}

#[test]
fn a_recent_song_dropped_outside_the_playlist_is_not_added() {
    let (_d, mut h) = recents(2);
    let from = row(&h, "Song 2");
    for to in [row(&h, "Song 1"), egui::pos2(900.0, 400.0)] {
        drag(&mut h, from, to);
        button(&mut h, to, false);
        assert!(names(&h).is_empty());
    }
    // The drag is over: a later release over the playlist adds nothing.
    let to = row(&h, "Playlists");
    button(&mut h, to, true);
    button(&mut h, to, false);
    assert!(names(&h).is_empty());
}

#[test]
fn a_missing_recent_song_cannot_be_dragged() {
    let (d, mut h) = recents(2);
    std::fs::remove_file(d.path().join("2.wav")).unwrap();
    drop(h);
    h = harness(&d.path().join("sessions"));
    until(&mut h, "the missing mark", |s| {
        s.files().recent().iter().any(|r| r.missing)
    });
    h.run_steps(3);
    let (from, to) = (row(&h, "Song 2"), row(&h, "Playlists"));
    drag(&mut h, from, to);
    button(&mut h, to, false);
    assert!(names(&h).is_empty());
}

/// A full recent list pushes the playlist below the fold: holding the song at the bottom edge
/// scrolls it into view.
#[test]
fn dragging_to_the_bottom_edge_scrolls_to_the_playlist() {
    let (_d, mut h) = recents(20);
    let from = row(&h, "Song 1");
    assert!(
        row(&h, "Playlists").y > 700.0,
        "the playlist starts out of view"
    );
    let edge = egui::pos2(from.x, 675.0);
    drag(&mut h, from, edge);
    h.run_steps(120);
    let y = row(&h, "Playlists").y;
    assert!(y < 640.0, "still at {y}");
    // Away from the edge it stops scrolling; the song drops on the section now in view.
    let to = row(&h, "Playlists");
    h.event(egui::Event::PointerMoved(to));
    h.run_steps(3);
    let to = row(&h, "Playlists");
    h.event(egui::Event::PointerMoved(to));
    h.run_steps(2);
    button(&mut h, to, false);
    assert_eq!(names(&h), ["1.wav"]);
}
