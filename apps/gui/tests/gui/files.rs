// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)]
//! Open, drop, restore, relink and save (M3-10b; SPEC-GUI-012, SPEC-SESS-020/023, SPEC-PLAY-001 AC4).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use lento_engine::{Engine, EngineConfig};
use lento_gui::App;
use lento_session::{Session, Store};
use lento_types::{TempoGrid, Time};

fn wav(dir: &Path, name: &str, secs: u32) -> PathBuf {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 8000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let p = dir.join(name);
    let mut w = hound::WavWriter::create(&p, spec).unwrap();
    for i in 0..8000 * secs {
        w.write_sample(((i % 80) as i16 - 40) * 100).unwrap();
    }
    w.finalize().unwrap();
    p
}

fn harness(sessions: &Path) -> Harness<'static, App> {
    let (engine, rx) = Engine::new(EngineConfig::default()).expect("null engine");
    let ctx = egui::Context::default();
    let mut app = App::new(&ctx, engine, rx, None, None);
    app.set_session_dir(Some(sessions.to_path_buf()));
    Harness::builder()
        .with_size(egui::vec2(1280.0, 720.0))
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.show(ui), app)
}

#[derive(Debug)]
struct Dropped(PathBuf);

impl egui::DroppedFile for Dropped {
    fn path(&self) -> &Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

fn drop_file(h: &mut Harness<'static, App>, p: &Path) {
    let f: egui::DroppedFileHandle = std::sync::Arc::new(Dropped(p.to_path_buf()));
    h.input_mut().dropped_files.push(f);
}

/// Steps frames (helper threads answer in the background) until `f` holds.
fn until(h: &mut Harness<'static, App>, what: &str, f: impl Fn(&App) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !f(h.state()) {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn session_for(store: &Store, song: &Path, f: impl FnOnce(&mut Session)) {
    let key = lento_session::fast_id(song).unwrap();
    let mut s = Session::default();
    f(&mut s);
    store.save_for(song, &key, &s).unwrap();
}

#[test]
fn dropping_a_file_loads_it() {
    let d = tempfile::tempdir().unwrap();
    let song = wav(d.path(), "a.wav", 3);
    let mut h = harness(&d.path().join("s"));
    drop_file(&mut h, &song);
    until(&mut h, "the title", |a| a.title().is_some());
    assert_eq!(h.state().title(), Some("a.wav"));
}

#[test]
fn reopening_restores_speed_pitch_loop_markers_and_grid() {
    let d = tempfile::tempdir().unwrap();
    let sessions = d.path().join("s");
    let song = wav(d.path(), "a.wav", 20);
    session_for(&Store::new(sessions.clone()), &song, |s| {
        s.playback.speed = 0.7;
        s.playback.pitch_semitones = 2;
        s.temp_loop = Some(lento_session::Loop {
            id: "temp".into(),
            a: 2.0,
            b: 6.0,
            enabled: true,
            ..Default::default()
        });
        s.add_marker(5.0, 0.0, Some("Verse"));
        s.set_tempo_grid(&TempoGrid::new(100.0, Time::from_secs(0.5), 4).value, true);
    });
    let mut h = harness(&sessions);
    drop_file(&mut h, &song);
    until(&mut h, "the restore", |a| {
        let v = a.files().view();
        v.region.is_some() && (v.speed.ratio() - 0.7).abs() < 1e-6 && v.pitch.semitones() == 2
    });
    let v = h.state().files().view();
    assert_eq!(v.pitch.semitones(), 2);
    assert_eq!(v.session.markers.len(), 1);
    assert!(v.looping);
    assert!(v.session.tempo.is_some());
    assert!(v.aux.grid.is_some());
    // The waveform draws the restored loop: one view for the session and the window.
    h.step();
    assert_eq!(h.state_mut().wave_mut().loop_ab, Some((2.0, 6.0)));
}

fn relink_scene() -> (tempfile::TempDir, Harness<'static, App>, PathBuf) {
    let d = tempfile::tempdir().unwrap();
    let sessions = d.path().join("s");
    let song = wav(d.path(), "a.wav", 5);
    session_for(&Store::new(sessions.clone()), &song, |s| {
        s.playback.speed = 0.6;
    });
    wav(d.path(), "a.wav", 6); // same path, new content
    let mut h = harness(&sessions);
    drop_file(&mut h, &song);
    until(&mut h, "the question", |a| a.files().asking());
    h.run();
    let _ = h.get_by_label("Is this the same song?");
    (d, h, song)
}

#[test]
fn relink_yes_reuses_the_old_session() {
    let (_d, mut h, _) = relink_scene();
    h.get_by_label("Yes").click();
    until(&mut h, "the restore", |a| {
        a.title().is_some() && (a.files().view().speed.ratio() - 0.6).abs() < 1e-6
    });
}

#[test]
fn relink_no_starts_fresh() {
    let (_d, mut h, _) = relink_scene();
    h.get_by_label("No").click();
    until(&mut h, "the load", |a| a.title().is_some());
    assert!(!h.state().files().asking());
    assert!((h.state().files().view().speed.ratio() - 1.0).abs() < 1e-6);
}

#[test]
fn a_bad_file_is_a_message_and_the_old_song_stays() {
    let d = tempfile::tempdir().unwrap();
    let song = wav(d.path(), "a.wav", 3);
    let junk = d.path().join("notes.txt");
    std::fs::write(&junk, "not audio").unwrap();
    let mut h = harness(&d.path().join("s"));
    drop_file(&mut h, &song);
    until(&mut h, "the title", |a| a.title().is_some());
    drop_file(&mut h, &junk);
    let end = Instant::now() + Duration::from_secs(20);
    while h.query_by_label_contains("Cannot open notes.txt").is_none() {
        assert!(Instant::now() < end, "no message");
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(h.state().title(), Some("a.wav"));
    // The old song's session is still the one saved, and the bad file is not recent.
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
    until(&mut h, "the recent list", |a| {
        !a.files().recent().is_empty()
    });
    let recent = h.state().files().recent();
    assert_eq!(recent.len(), 1);
    assert!(recent[0].path.ends_with("a.wav"));
}

#[test]
fn closing_the_window_saves_the_session() {
    let d = tempfile::tempdir().unwrap();
    let sessions = d.path().join("s");
    let song = wav(d.path(), "a.wav", 3);
    let mut h = harness(&sessions);
    drop_file(&mut h, &song);
    until(&mut h, "the song loaded", |a| {
        a.files().view().duration > 0.0
    });
    drop(h); // no `on_exit`: `Files` saves on drop
    let key = lento_session::fast_id(&song).unwrap();
    let path = Store::new(sessions).path_for(&key).unwrap();
    assert!(path.exists(), "no session at {}", path.display());
}

#[test]
fn ctrl_s_saves_and_the_song_is_listed_as_recent() {
    let d = tempfile::tempdir().unwrap();
    let song = wav(d.path(), "a.wav", 3);
    let mut h = harness(&d.path().join("s"));
    drop_file(&mut h, &song);
    until(&mut h, "the title", |a| a.title().is_some());
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
    until(&mut h, "the recent list", |a| {
        !a.files().recent().is_empty()
    });
    assert!(h.state().files().recent()[0].path.ends_with("a.wav"));
    let _ = h.get_by_label("Session saved");
}

#[test]
fn file_open_recent_lists_the_recent_songs_and_opens_one() {
    let d = tempfile::tempdir().unwrap();
    let a = wav(d.path(), "a.wav", 3);
    let b = wav(d.path(), "b.wav", 3);
    let mut h = harness(&d.path().join("s"));
    h.get_by_label("File").click();
    h.run();
    // Nothing recent yet: the entry is there but disabled.
    assert!(
        h.get_by_label_contains("Open Recent")
            .accesskit_node()
            .is_disabled()
    );
    h.key_press(egui::Key::Escape);
    h.run();
    drop_file(&mut h, &a);
    until(&mut h, "song a", |a| a.title() == Some("a.wav"));
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::S);
    until(&mut h, "recent a", |a| !a.files().recent().is_empty());
    drop_file(&mut h, &b);
    until(&mut h, "song b", |a| a.title() == Some("b.wav"));
    h.get_by_label("File").click();
    h.run_steps(3);
    h.get_by_label_contains("Open Recent").click();
    h.run_steps(3);
    h.get_by_label("a.wav").click();
    until(&mut h, "song a again", |a| a.title() == Some("a.wav"));
}
