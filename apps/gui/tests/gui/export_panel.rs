// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)]
//! The Export tab (M4-18; SPEC-GUI-014, SPEC-EXP-031 AC1/AC2, SPEC-EXP-040).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui::Modifiers;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use lento_control::{Shell, Tab};
use lento_engine::{Engine, EngineConfig, PlayState};
use lento_gui::App;
use lento_types::Speed;

fn wav(dir: &Path, secs: u32) -> PathBuf {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 8000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let p = dir.join("a.wav");
    let mut w = hound::WavWriter::create(&p, spec).unwrap();
    for i in 0..8000 * secs {
        w.write_sample(((i % 80) as i16 - 40) * 100).unwrap();
    }
    w.finalize().unwrap();
    p
}

fn until(h: &mut Harness<'static, App>, what: &str, f: impl Fn(&App) -> bool) {
    let end = Instant::now() + Duration::from_secs(120);
    while !f(h.state()) {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn scene(secs: u32) -> (tempfile::TempDir, PathBuf, Harness<'static, App>) {
    let d = tempfile::tempdir().unwrap();
    let song = wav(d.path(), secs);
    let (engine, rx) = Engine::new(EngineConfig::default()).unwrap();
    let mut app = App::new(&egui::Context::default(), engine, rx, None, None);
    app.set_session_dir(Some(d.path().join("s")));
    app.set_shell(Shell {
        sidebar: false,
        drawer: true,
        tab: Tab::Export,
        trainer_strip: true,
    });
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 1400.0))
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.state().open_file(song.clone());
    // Restore's params echoes too (a late one would reset the speed a test sets on the view),
    // and the auto-play: the snapshots show the pause button, never a race with it.
    until(&mut h, "the song playing", |a| {
        a.files().ready() && a.play_state() == PlayState::Playing
    });
    h.step();
    (d, song, h)
}

fn click(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_label(label).click();
    h.step();
    h.step();
}

fn done(h: &mut Harness<'static, App>) {
    until(h, "the export to end", |a| !a.export_running());
}

#[test]
fn exports_each_format_and_shows_the_suffixed_title() {
    let (d, _song, mut h) = scene(3);
    h.state_mut().view_mut().speed = Speed::from_percent(75.0).value;
    h.step();
    let _ = h.get_by_label("Title: a (75.0%)");
    for (label, file) in [
        ("FLAC 16-bit", "a-75.flac"),
        ("Ogg Vorbis", "a-75.ogg"),
        ("Opus", "a-75.opus"),
        ("WAV 24-bit", "a-75.wav"),
    ] {
        click(&mut h, label);
        let _ = h.get_by_label_contains(file);
        click(&mut h, "Start export");
        done(&mut h);
        let out = d.path().join(file);
        assert!(out.metadata().unwrap().len() > 100, "{label}");
    }
    let _ = h.get_by_label_contains("Exported");
}

#[test]
fn volume_rate_and_browse_controls_are_in_the_tab() {
    // SPEC-EXP-004, SPEC-EXP-003 AC4: apply volume (off by default), a rate choice, Browse.
    let (d, _song, mut h) = scene(2);
    let _ = h.get_by_label("Browse...");
    click(&mut h, "Apply volume to export");
    click(&mut h, "48 kHz");
    click(&mut h, "Start export");
    done(&mut h);
    let r = hound::WavReader::open(d.path().join("a-100.wav")).unwrap();
    assert_eq!(r.spec().sample_rate, 48_000);
}

#[test]
fn an_existing_file_is_replaced_only_after_a_yes() {
    let (d, _song, mut h) = scene(2);
    let out = d.path().join("a-100.wav");
    std::fs::write(&out, b"keep").unwrap();
    click(&mut h, "Start export");
    let _ = h.get_by_label("a-100.wav exists. Replace it?");
    assert!(!h.state().export_running());
    click(&mut h, "Keep it");
    assert_eq!(std::fs::read(&out).unwrap(), b"keep");
    click(&mut h, "Start export");
    click(&mut h, "Replace");
    done(&mut h);
    assert!(std::fs::read(&out).unwrap().len() > 100);
}

#[test]
fn cancel_leaves_no_file_and_ctrl_e_opens_the_tab() {
    // 30 s of 8 kHz mono (was 10 min: 43 s per run). A slow renderer (lavapipe frames) can let the export end
    // before the click lands, so the Cancel button is only pressed while it still runs; the
    // 1 s cancel and the missing partial file are pinned in `lento-render` (background tests).
    let (d, _song, mut h) = scene(30);
    h.get_by_label("Start export").click();
    h.step();
    let mut cancelled = false;
    if let (true, Some(b)) = (
        h.state().export_running(),
        h.query_by_label("Cancel export"),
    ) {
        b.click();
        cancelled = true;
    }
    done(&mut h);
    let status = h.state().export_status().to_string();
    if cancelled {
        assert!(
            status == "Export cancelled" || status.starts_with("Exported"),
            "{status}"
        );
    }
    let names: Vec<_> = std::fs::read_dir(d.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert!(
        !names.iter().any(|n| n.to_string_lossy().contains(".part")),
        "{names:?}"
    );
    // Ctrl+E closes the open Export tab and opens it again.
    h.key_press_modifiers(Modifiers::COMMAND, egui::Key::E);
    h.step();
    assert!(!h.state().shell().drawer);
    h.key_press_modifiers(Modifiers::COMMAND, egui::Key::E);
    h.step();
    assert!(h.state().shell().drawer);
}

/// The tab with a song loaded from a fixed folder (the file line shows the path).
fn snapshot(name: &str, c: lento_gui::theme::ThemeChoice) {
    // A fixed base, not `temp_dir()`: the panel shows the output path, and a `TMPDIR` of another
    // length (xtask, vps jobs) wraps that label and changes the drawer's scroll height.
    let base = if cfg!(unix) {
        std::path::PathBuf::from("/tmp")
    } else {
        std::env::temp_dir()
    };
    let dir = base.join(format!("lento-export-snap-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let song = wav(&dir, 2);
    let (engine, rx) = Engine::new(EngineConfig::default()).unwrap();
    let mut app = App::new(&egui::Context::default(), engine, rx, None, None);
    app.set_theme(c);
    app.set_session_dir(Some(dir.join("s")));
    app.set_shell(Shell {
        sidebar: false,
        drawer: true,
        tab: Tab::Export,
        trainer_strip: true,
    });
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 720.0))
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.state().open_file(song);
    // Wait for the auto-play first: a Space before it starts would start playback instead.
    until(&mut h, "the song playing", |a| {
        a.files().ready() && a.play_state() == PlayState::Playing
    });
    click(&mut h, "Opus");
    // The song plays from the start: stop and rewind so the clock reads the same each run.
    h.key_press(egui::Key::Space);
    until(&mut h, "playback stopped", |a| {
        a.play_state() != PlayState::Playing
    });
    h.key_press(egui::Key::Home);
    h.step();
    h.step();
    let _ = h.get_by_label("Start export");
    h.snapshot(name);
}

#[test]
fn snapshot_dark() {
    snapshot("export_dark", lento_gui::theme::ThemeChoice::Dark);
}

#[test]
fn snapshot_light() {
    snapshot("export_light", lento_gui::theme::ThemeChoice::Light);
}
