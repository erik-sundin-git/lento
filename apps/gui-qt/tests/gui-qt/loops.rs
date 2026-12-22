// SPDX-License-Identifier: GPL-3.0-or-later
//! Q8: markers in the waveform and the "Loops & markers" page. Presenter tests without Qt
//! (marker hit-test at a zoom and a device pixel ratio, drag, Alt pan, the page's rows, the
//! `Player` actions, snap_edge), the QML tests on a real song (`qml/input/tst_loops.qml`) and
//! two snapshots (`markers_waveform`, `loops_page`, xcb only; `qml/wave/LoopsRoot.qml`).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use lento_control::{Action, Pitch, Speed, new_view};
use lento_gui_qt::loops::Rows;
use lento_gui_qt::player::Setup;
use lento_gui_qt::wave::{Feed, Wave};
use lento_gui_qt::wave_input::{Mods, Out};

use crate::harness::{run_app, text};
use crate::player::{Rig, temp_dir, wav};
use crate::qmltest::parse_failures;
use crate::snapshot::assert_snapshot;

fn set(w: &mut Wave, markers: &[(&str, &str, f64)]) {
    w.set_markers(markers.iter().copied());
}

/// A 60 s song at 600 logical px (0.1 s per px), 300 px tall, markers at 12 s (x 120), 40 s.
fn wave() -> Wave {
    let mut w = Wave::new();
    w.viewport_mut().set_width(600.0);
    w.set_height(300.0);
    w.follow(Feed {
        duration: 60.0,
        ..Feed::default()
    });
    set(&mut w, &[("a", "a", 12.0), ("b", "b", 40.0)]);
    w
}

#[test]
fn marker_hit_test_follows_zoom_and_uses_logical_pixels() {
    let mut w = wave();
    // The bottom 26 px strip, within 8 px of the line.
    assert_eq!(w.marker_at(120.0, 290.0).map(|m| m.id.as_str()), Some("a"));
    assert_eq!(w.marker_at(127.0, 280.0).map(|m| m.id.as_str()), Some("a"));
    assert!(w.marker_at(129.0, 290.0).is_none(), "9 px away");
    assert!(w.marker_at(120.0, 270.0).is_none(), "above the strip");
    // Zoomed in 2x around x 300 (30 s): the marker moves to x = 300 - 18 s / 0.05 = -60 and
    // the 40 s one to x = 300 + 10 s / 0.05 = 500.
    w.viewport_mut().zoom_at(300.0, 0.5);
    assert!(w.marker_at(120.0, 290.0).is_none(), "the old place");
    assert_eq!(w.marker_at(500.0, 290.0).map(|m| m.id.as_str()), Some("b"));
    // A device pixel ratio changes only the columns, never the hit-test.
    let _ = w.columns(2.0, 4096);
    assert_eq!(w.marker_at(500.0, 290.0).map(|m| m.id.as_str()), Some("b"));
    assert_eq!(w.marker_at(508.0, 290.0).map(|m| m.id.as_str()), Some("b"));
}

#[test]
fn a_marker_click_seeks_to_the_marker_not_the_pointer() {
    let mut w = wave();
    w.press(123.0, 290.0, false);
    assert_eq!(w.drag(124.0), Out::None, "under 3 px");
    assert_eq!(w.release(124.0, false), Out::Seek(12.0));
}

#[test]
fn a_marker_drag_previews_then_moves_it_on_release() {
    let mut w = wave();
    w.press(120.0, 290.0, false);
    let out = w.drag(220.0);
    assert_eq!(
        out,
        Out::MarkerPreview {
            id: "a".into(),
            t: 22.0
        }
    );
    let json = w.take_markers_json().expect("preview changes the markers");
    assert!(
        json.contains("\"t\":22") && json.contains("\"t\":40"),
        "{json}"
    );
    assert_eq!(
        w.release(220.0, false),
        Out::MarkerMove {
            id: "a".into(),
            t: 22.0
        }
    );
    // The diamond stays where it was dropped until the session shows the new time.
    set(&mut w, &[("a", "a", 12.0), ("b", "b", 40.0)]);
    assert!(
        w.take_markers_json().is_none_or(|j| j.contains("\"t\":22")),
        "no flash back to 12 s"
    );
    set(&mut w, &[("a", "a", 22.0), ("b", "b", 40.0)]);
    let json = w.take_markers_json().expect("session moved");
    assert!(
        json.contains("\"t\":22") && !json.contains("\"t\":12"),
        "{json}"
    );
    // Above the strip the same x is an ordinary drag start, not the marker.
    w.press(120.0, 100.0, false);
    assert!(matches!(w.drag(220.0), Out::Preview { .. }));
}

#[test]
fn a_cancelled_marker_drag_leaves_the_marker_where_it_was() {
    let mut w = wave();
    w.press(120.0, 290.0, false);
    let _ = w.drag(220.0);
    let _ = w.take_markers_json();
    w.cancel();
    let json = w.take_markers_json().expect("preview dropped");
    assert!(json.contains("\"t\":12"), "{json}");
}

#[test]
fn double_click_on_a_marker_asks_to_rename_it() {
    let mut w = wave();
    w.press(120.0, 290.0, false);
    assert_eq!(w.double_click(120.0), Out::MarkerRename("a".into()));
}

#[test]
fn alt_drag_pans_and_never_makes_a_loop_or_seeks() {
    let mut w = wave();
    w.viewport_mut().zoom_at(300.0, 0.5);
    let s = w.viewport().start();
    w.press_with(
        300.0,
        100.0,
        Mods {
            shift: false,
            alt: true,
        },
    );
    assert_eq!(w.drag(301.0), Out::None, "under the threshold");
    let out = w.drag(350.0);
    assert!(
        matches!(out, Out::Pan(dx) if (dx - 50.0).abs() < 1e-4),
        "{out:?}"
    );
    assert!(
        w.viewport().start() < s,
        "dragging right shows earlier time (the content follows the pointer)"
    );
    assert_eq!(w.release(350.0, false), Out::None);
}

#[test]
fn marker_json_is_escaped() {
    let mut w = wave();
    set(&mut w, &[("q", "say \"hi\"\\", 1.0)]);
    let json = w.take_markers_json().expect("changed");
    assert!(json.contains(r#""label":"say \"hi\"\\""#), "{json}");
    assert!(w.take_markers_json().is_none(), "only once per change");
}

#[test]
fn rows_list_loops_and_markers_in_time_order_with_times_and_progress() {
    let mut v = new_view(Default::default(), Speed::NORMAL, Pitch::default());
    v.duration = 60.0;
    v.session.add_marker(20.0, 60.0, None);
    v.session.add_marker(5.0, 60.0, Some("Verse"));
    let c = v.set_region(10.0, 12.0);
    v.note_sent(&c);
    v.save_loop_named("Late");
    let c = v.set_region(1.0, 2.0);
    v.note_sent(&c);
    v.save_loop_named("Early");
    v.session.loops[0].personal_best = Some(0.9);
    let r = Rows::of(&v);
    let early = r.loops.find("Early").expect("early");
    assert!(early < r.loops.find("Late").expect("late"), "{}", r.loops);
    assert!(r.loops.contains("\"aText\":\"0:01.0\"") && r.loops.contains("\"best\":\"90 %\""));
    let verse = r.markers.find("Verse").expect("verse");
    assert!(
        r.markers.contains("\"number\":1") && verse < r.markers.find("\"number\":2").expect("2")
    );
    assert!(r.markers.contains("\"tText\":\"0:05.0\""));
    assert_eq!(r.suggested, "Loop 1");
    assert_eq!(
        Rows::of(&v),
        r,
        "the same view gives the same rows (no change signal)"
    );
}

fn rig_with_song(name: &str, secs: u32) -> (Rig, PathBuf) {
    let dir = temp_dir(name);
    let song = wav(&dir, secs);
    let mut r = Rig::new(Setup::default());
    r.player.open(song);
    r.until("loaded", |p| p.shown().duration > f64::from(secs) - 0.1);
    r.player.pause();
    (r, dir)
}

#[test]
fn snap_edge_takes_a_marker_then_a_zero_crossing() {
    let (mut r, dir) = rig_with_song("snap", 4);
    r.player.seek(1.0);
    r.player.apply_action(Action::AddMarker);
    let m = r.player.view().marker_rows()[0].t;
    assert!((m - 1.0).abs() < 0.3, "marker near the playhead: {m}");
    // Within tolerance of the marker: the marker, whatever the samples do.
    assert_eq!(r.player.snap_edge(m + 0.004, 0.005), m);
    // Away from it: the nearest zero crossing of the 100 Hz saw (every 10 ms), not `t`.
    let snapped = r.player.snap_edge(2.0013, 0.004);
    assert!(
        (snapped - 2.0).abs() < 2e-3 && snapped != 2.0013,
        "{snapped}"
    );
    assert_eq!(
        r.player.snap_edge(3.3, 0.0),
        3.3,
        "no tolerance, nothing to snap to"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn gestures_and_page_edits_mark_the_session_changed_and_the_loop_the_users() {
    let (mut r, dir) = rig_with_song("dirty", 4);
    for edit in [0, 1, 2] {
        r.player.edit_quiet(|v| {
            (v.aux.dirty, v.aux.keyed) = (false, false);
            vec![]
        });
        match edit {
            0 => r.player.drag_loop(1.0, 2.0, true),
            1 => r.player.drag_flag(true, 0.5, true),
            _ => r.player.save_loop("x"),
        }
        let a = &r.player.view().aux;
        assert!(a.dirty && a.keyed, "edit {edit}");
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_page_actions_edit_loops_and_markers_through_control() {
    let (mut r, dir) = rig_with_song("actions", 6);
    r.player.set_loop(1.0, 2.0);
    r.until("loop", |p| p.shown().loop_a == 1.0);
    r.player.save_loop("Riff");
    let id = r.player.view().loop_rows()[0].id.clone();
    assert_eq!(r.player.view().loop_rows()[0].name, "Riff");
    r.player.rename_loop(&id, "Riff 2");
    assert_eq!(r.player.view().loop_rows()[0].name, "Riff 2");
    r.player.set_loop_text(&id, "0:03", "0:04.5");
    let l = &r.player.view().loop_rows()[0];
    assert_eq!((l.a, l.b), (3.0, 4.5));
    r.player.set_loop(0.5, 0.8);
    r.player.recall_loop(&id);
    r.until("recalled", |p| {
        p.shown().loop_a == 3.0 && p.shown().loop_b == 4.5
    });

    r.player.seek(1.0);
    r.player.apply_action(Action::AddMarker);
    r.player.seek(5.0);
    r.player.apply_action(Action::AddMarker);
    let rows = r.player.view().marker_rows();
    assert_eq!(rows.len(), 2);
    r.player.rename_marker(&rows[0].id, "Verse");
    r.player.move_marker(&rows[1].id, 4.0);
    let rows = r.player.view().marker_rows();
    assert_eq!((rows[0].label.as_str(), rows[1].t), ("Verse", 4.0));
    r.player.loop_from_marker(&rows[0].id);
    r.until("loop between markers", |p| p.shown().loop_b == rows[1].t);
    r.player.delete_marker(&rows[1].id);
    assert_eq!(r.player.view().marker_rows().len(), 1);
    r.player.delete_loop(&id);
    assert!(r.player.view().loop_rows().is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn edit_menu_set_a_and_b_put_the_loop_edges_at_the_playhead() {
    let (mut r, dir) = rig_with_song("setab", 6);
    r.player.seek(1.0);
    r.until("at 1", |p| p.shown().position >= 1.0);
    r.player.apply_action(Action::SetA);
    r.player.seek(3.0);
    r.until("at 3", |p| p.shown().position >= 3.0);
    r.player.apply_action(Action::SetB);
    let end = Instant::now() + Duration::from_millis(300);
    r.until("settled", |_| Instant::now() >= end);
    let s = r.player.shown();
    assert!(s.loop_a >= 0.9 && s.loop_a < 1.5, "A {}", s.loop_a);
    assert!(s.loop_b > s.loop_a + 1.0, "B {} A {}", s.loop_b, s.loop_a);
    let _ = std::fs::remove_dir_all(dir);
}

/// A mono 8 kHz sine WAV of `secs` s for the QML tests and snapshots.
fn song(dir: &Path, secs: u32) -> PathBuf {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 8000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let p = dir.join("song.wav");
    let mut w = hound::WavWriter::create(&p, spec).expect("create wav");
    for i in 0..8000 * secs {
        let t = f64::from(i) / 8000.0;
        let env = 0.15 + 0.75 * (std::f64::consts::PI * t / 6.0).sin().abs();
        let v = env * (std::f64::consts::TAU * 220.0 * t).sin();
        w.write_sample((v * 30000.0) as i16).expect("write sample");
    }
    w.finalize().expect("finish wav");
    p
}

#[test]
fn qml_markers_loops_page_snap_pan_and_edit_menu() {
    let dir = temp_dir("loops-qml");
    song(&dir, 12);
    let src = format!(
        "{}/tests/gui-qt/qml/input/tst_loops.qml",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::copy(src, dir.join("tst_loops.qml")).expect("copy qml test");
    let out = run_app(&["--qmltest", dir.to_str().expect("utf-8")]);
    let log = text(&out);
    let failures = parse_failures(&log);
    assert!(
        out.status.code() == Some(0) && failures.is_empty() && log.contains("Totals:"),
        "exit {:?}, failures {failures:#?}\n{log}",
        out.status.code()
    );
    let _ = std::fs::remove_dir_all(dir);
}

fn root_url() -> String {
    format!(
        "file://{}/tests/gui-qt/qml/wave/LoopsRoot.qml",
        env!("CARGO_MANIFEST_DIR")
    )
}

#[test]
fn waveform_with_markers_matches_golden() {
    let dir = temp_dir("markers-shot");
    let path = song(&dir, 12);
    let url = root_url();
    assert_snapshot(
        "markers_waveform",
        &["--qml", &url, "--song", path.to_str().expect("utf-8")],
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn loops_page_matches_golden() {
    let dir = temp_dir("loops-page-shot");
    let path = song(&dir, 12);
    let url = root_url();
    assert_snapshot(
        "loops_page",
        &[
            "--qml",
            &url,
            "--song",
            path.to_str().expect("utf-8"),
            "--page",
        ],
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn practice_settings_reach_the_engine_and_the_rows() {
    let (mut r, dir) = rig_with_song("practice", 4);
    r.player.set_practice("delay", "2");
    r.player.set_practice("passes", "3");
    r.player.set_practice("gap", "1.5");
    let pr = &r.player.view().aux.pr;
    assert_eq!((pr.start_delay, pr.loop_count), (2.0, Some(3)));
    r.until("engine has the delay", |p| {
        p.engine().snapshot().params.start_delay == 2.0
    });
    r.player.set_practice("gap", "loop");
    assert!(r.player.view().aux.pr.gap_loop);
    let rows = Rows::of(r.player.view());
    assert!(rows.practice.contains("\"delay\":2") && rows.practice.contains("\"passes\":3"));
    assert!(rows.practice.contains("\"gapLoop\":true"));
    r.player.set_practice("passes", "many");
    assert!(
        r.player.view().aux.pr.loop_count == Some(3),
        "a bad value keeps the old one"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn rewind_on_stop_is_saved_to_the_config_and_wins_over_a_songs_own_value() {
    let (mut r, dir) = rig_with_song("rewind", 4);
    let cfg = dir.join("config.toml");
    r.player.set_rewind_on_stop(2.5, Some(cfg.clone()));
    r.until("engine rewind", |p| {
        p.engine().snapshot().params.rewind_on_stop == 2.5
    });
    assert!(
        Rows::of(r.player.view())
            .practice
            .contains("\"rewind\":2.5")
    );
    // The writer thread is async: the file appears shortly, and a reload reads the value.
    let end = Instant::now() + Duration::from_secs(10);
    let read = || {
        lento_config::load(&lento_config::Overrides {
            config: Some(cfg.clone()),
            ..Default::default()
        })
        .ok()
        .and_then(|c| c.config.playback.rewind_on_stop)
    };
    while read() != Some(2.5) {
        assert!(Instant::now() < end, "config not written: {:?}", read());
        std::thread::sleep(Duration::from_millis(50));
    }
    // A song with its own value follows the edit instead of ignoring it.
    r.player.edit_quiet(|v| {
        v.session.playback.rewind_on_stop_s = 4.0;
        vec![v.rewind_command()]
    });
    r.player.set_rewind_on_stop(1.0, None);
    r.until("song value follows", |p| {
        p.engine().snapshot().params.rewind_on_stop == 1.0
    });
    assert!(Rows::of(r.player.view()).practice.contains("\"rewind\":1"));
    let _ = std::fs::remove_dir_all(dir);
}
