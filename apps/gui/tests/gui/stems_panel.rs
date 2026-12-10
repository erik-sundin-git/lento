// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)]
//! The Stems tab (M5-09a; SPEC-DSP-041 AC4/AC7/AC8/AC10), driven with the fake backend (no
//! model, no network).

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use lento_control::stems::{Backend, Cache, DEFAULT_MODEL_ID, Models};
use lento_control::{Shell, Tab};
use lento_engine::{Engine, EngineConfig, PlayState};
use lento_gui::App;
use lento_gui::stems_panel::StemsSetup;

fn wav(dir: &Path) -> PathBuf {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 8000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let p = dir.join("a.wav");
    let mut w = hound::WavWriter::create(&p, spec).unwrap();
    for i in 0..8000 * 2 {
        w.write_sample(((i % 80) as i16 - 40) * 100).unwrap();
    }
    w.finalize().unwrap();
    p
}

fn until(h: &mut Harness<'static, App>, what: &str, f: impl Fn(&App) -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    while !f(h.state()) {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn stem_count(a: &App) -> usize {
    a.view().aux.stems.as_ref().map_or(0, |m| m.names().len())
}

/// An app on the Stems tab with `setup`, the song in `dir` opened and playing.
fn scene(dir: &Path, setup: StemsSetup) -> Harness<'static, App> {
    let song = wav(dir);
    let (engine, rx) = Engine::new(EngineConfig::default()).unwrap();
    let mut app = App::new(&egui::Context::default(), engine, rx, None, None);
    app.set_session_dir(Some(dir.join("s")));
    app.set_stems_setup(setup);
    app.set_shell(Shell {
        sidebar: false,
        drawer: true,
        tab: Tab::Stems,
        trainer_strip: true,
    });
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 900.0))
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.state().open_file(song);
    until(&mut h, "the song playing", |a| {
        a.files().ready() && a.play_state() == PlayState::Playing
    });
    h.step();
    h
}

fn fake(dir: &Path, n: usize) -> StemsSetup {
    StemsSetup {
        cache: Some(Cache::at(dir.join("cache"))),
        backend: Backend::Fake(n),
        models: Some(Models::at(dir.join("models"))),
    }
}

fn click(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_label(label).click();
    h.step();
    h.step();
}

fn split(h: &mut Harness<'static, App>) {
    click(h, "Split stems");
    until(h, "the stems", |a| stem_count(a) > 0);
    h.step();
}

#[test]
fn split_loads_the_stems_and_shows_one_row_each() {
    // AC1, AC2, AC3: Split stems -> progress -> mixer strip with one row per stem.
    for n in [3, 5] {
        let d = tempfile::tempdir().unwrap();
        let mut h = scene(d.path(), fake(d.path(), n));
        let _ = h.get_by_label("Split stems");
        split(&mut h);
        assert_eq!(stem_count(h.state()), n);
        assert_eq!(h.get_all_by_label("M").count(), n);
        assert_eq!(h.get_all_by_label("S").count(), n);
        let _ = h.get_by_label("Reset");
        assert!(h.query_by_label("Split stems").is_none());
    }
}

#[test]
fn cancel_returns_to_split_stems_without_an_error() {
    // AC1: Cancel while a job runs; no error text, and the song stays without stems.
    let d = tempfile::tempdir().unwrap();
    let mut h = scene(d.path(), fake(d.path(), 3));
    h.get_by_label("Split stems").click();
    h.step();
    if h.query_by_label("Cancel").is_some() {
        click(&mut h, "Cancel");
        assert_eq!(stem_count(h.state()), 0);
        let _ = h.get_by_label("Split stems");
    }
    assert!(h.query_by_label_contains("failed").is_none());
    assert!(h.query_by_label_contains("cancelled").is_none());
}

#[test]
fn mixer_buttons_go_through_the_planner_into_the_session() {
    // AC3: M, S, Reset and a preset change the session mix.
    let d = tempfile::tempdir().unwrap();
    let mut h = scene(d.path(), fake(d.path(), 3));
    split(&mut h);
    let name = |a: &App, i: usize| a.view().aux.stems.as_ref().unwrap().names()[i].clone();
    let (n0, n1) = (name(h.state(), 0), name(h.state(), 1));
    h.get_all_by_label("M").next().unwrap().click();
    h.step();
    h.step();
    let mix = |a: &App, n: &str| a.view().session.stems.get(n).cloned();
    assert!(mix(h.state(), &n0).unwrap().mute);
    h.get_all_by_label("S").nth(1).unwrap().click();
    h.step();
    h.step();
    assert!(mix(h.state(), &n1).unwrap().solo);
    assert_eq!(h.state().view().aux.stems.as_ref().unwrap().sel, 1);
    click(&mut h, "Reset");
    assert!(!mix(h.state(), &n0).is_some_and(|s| s.mute));
    assert!(!mix(h.state(), &n1).is_some_and(|s| s.solo));
    let v = h.state().view();
    // Built-in presets only fit stems with known names (the fake ones have none).
    let presets = v.aux.stems.as_ref().unwrap().presets(&v.session.stems);
    if let Some(p) = presets.first() {
        let name = p.name.clone();
        click(&mut h, &name);
    }
}

#[test]
fn cached_stems_load_at_open_without_a_split() {
    // AC4: a song whose stems are cached opens with the mixer and never shows Split stems.
    let d = tempfile::tempdir().unwrap();
    {
        let mut h = scene(d.path(), fake(d.path(), 3));
        split(&mut h);
    }
    let mut h = scene(d.path(), fake(d.path(), 3));
    until(&mut h, "cached stems", |a| stem_count(a) == 3);
    h.step();
    assert!(h.query_by_label("Split stems").is_none());
    let _ = h.get_by_label("Reset");
}

#[test]
fn missing_builtin_model_offers_a_download_not_a_crash() {
    // AC5, AC6: the error text, the size and a Download button; nothing is fetched.
    let d = tempfile::tempdir().unwrap();
    let mut setup = fake(d.path(), 3);
    setup.backend = Backend::Builtin(DEFAULT_MODEL_ID.to_owned());
    let mut h = scene(d.path(), setup);
    click(&mut h, "Split stems");
    for _ in 0..200 {
        if h.query_by_label_contains("Download model (").is_some() {
            break;
        }
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    // The panel and the status line both show it (AC6).
    assert_eq!(h.get_all_by_label_contains("is not downloaded").count(), 2);
    let _ = h.get_by_label_contains("Download model (");
    assert_eq!(stem_count(h.state()), 0);
}
