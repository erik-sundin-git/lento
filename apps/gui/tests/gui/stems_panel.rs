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
use lento_gui::stems_panel::{FakeDownload, StemsSetup};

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
pub(super) fn scene(dir: &Path, setup: StemsSetup) -> Harness<'static, App> {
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
        .with_size(egui::vec2(1280.0, 1400.0))
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.state().open_file(song);
    until(&mut h, "the song playing", |a| {
        a.files().ready() && a.play_state() == PlayState::Playing
    });
    h.step();
    h
}

pub(super) fn fake(dir: &Path, n: usize) -> StemsSetup {
    StemsSetup {
        cache: Some(Cache::at(dir.join("cache"))),
        backend: Backend::Fake(n),
        models: Some(Models::at(dir.join("models"))),
        fake_download: None,
    }
}

fn click(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_label(label).click();
    h.step();
    h.step();
}

pub(super) fn split(h: &mut Harness<'static, App>) {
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
        assert_eq!(h.get_all_by_label_contains("Mute ").count(), n);
        assert_eq!(h.get_all_by_label_contains("Solo ").count(), n);
        let _ = h.get_by_label("Reset");
        assert!(h.query_by_label("Split stems").is_none());
    }
}

fn slow(dir: &Path) -> StemsSetup {
    StemsSetup {
        backend: Backend::FakeSlow(3, 400),
        ..fake(dir, 3)
    }
}

/// Steps for `ms` of wall time (a cancelled split needs a moment to stop).
fn settle(h: &mut Harness<'static, App>, ms: u64) {
    let end = Instant::now() + Duration::from_millis(ms);
    while Instant::now() < end {
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn cache_files(dir: &Path) -> usize {
    fn walk(p: &Path) -> usize {
        std::fs::read_dir(p).map_or(0, |r| {
            r.flatten()
                .map(|e| {
                    if e.path().is_dir() {
                        walk(&e.path())
                    } else {
                        1
                    }
                })
                .sum()
        })
    }
    walk(&dir.join("cache"))
}

/// Steps until the progress bar of a running split shows.
fn until_splitting(h: &mut Harness<'static, App>) {
    let end = Instant::now() + Duration::from_secs(30);
    while h.query_by_label_contains("Splitting").is_none() {
        assert!(Instant::now() < end, "the split never started");
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn cancel_returns_to_split_stems_without_an_error() {
    // AC1: Cancel a running split: back to Split stems, no error, no stems, no cache entry.
    let d = tempfile::tempdir().unwrap();
    let mut h = scene(d.path(), slow(d.path()));
    click(&mut h, "Split stems");
    until_splitting(&mut h);
    click(&mut h, "Cancel");
    let _ = h.get_by_label("Split stems");
    settle(&mut h, 2500);
    assert_eq!(stem_count(h.state()), 0);
    assert!(h.query_by_label_contains("failed").is_none());
    assert!(h.query_by_label_contains("cancelled").is_none());
    assert_eq!(cache_files(d.path()), 0, "a cancelled split caches nothing");
}

#[test]
fn a_split_of_the_old_song_is_stopped_and_dropped_when_the_song_changes() {
    // The result of a split must never load into another song, and the split must stop.
    let d = tempfile::tempdir().unwrap();
    let mut h = scene(d.path(), slow(d.path()));
    click(&mut h, "Split stems");
    until_splitting(&mut h);
    let b = d.path().join("b.wav");
    std::fs::copy(d.path().join("a.wav"), &b).unwrap();
    h.state().open_file(b);
    settle(&mut h, 3500);
    assert_eq!(stem_count(h.state()), 0);
    let _ = h.get_by_label("Split stems");
    assert_eq!(cache_files(d.path()), 0);
}

#[test]
fn cached_stems_are_not_offered_through_restore() {
    // The look-up and the track build run on a worker: nothing is left in `stems_offer`.
    let d = tempfile::tempdir().unwrap();
    {
        let mut h = scene(d.path(), fake(d.path(), 3));
        split(&mut h);
    }
    let mut h = scene(d.path(), fake(d.path(), 3));
    assert!(h.state().view().aux.stems_offer.is_none());
    until(&mut h, "cached stems", |a| stem_count(a) == 3);
}

#[test]
fn mixer_buttons_go_through_the_planner_into_the_session() {
    // AC3: M, S, Reset and a preset change the session mix.
    let d = tempfile::tempdir().unwrap();
    let mut h = scene(d.path(), fake(d.path(), 3));
    split(&mut h);
    let name = |a: &App, i: usize| a.view().aux.stems.as_ref().unwrap().names()[i].clone();
    let (n0, n1) = (name(h.state(), 0), name(h.state(), 1));
    h.get_all_by_label_contains("Mute ").next().unwrap().click();
    h.step();
    h.step();
    let mix = |a: &App, n: &str| a.view().session.stems.get(n).cloned();
    assert!(mix(h.state(), &n0).unwrap().mute);
    h.get_all_by_label_contains("Solo ").nth(1).unwrap().click();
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

/// The `.wav` files in `dir`.
fn wavs(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "wav"))
        .collect()
}

/// Exports with the Export tab's WAV 16-bit button and returns the file's RMS.
fn export_rms(h: &mut Harness<'static, App>, dir: &Path, keep_as: &str) -> f64 {
    let mut shell = h.state().shell();
    shell.tab = Tab::Export;
    h.state_mut().set_shell(shell);
    h.step();
    let before = wavs(dir);
    click(h, "WAV 16-bit");
    click(h, "Start export");
    until(h, "the export to end", |a| !a.export_running());
    let mut new: Vec<PathBuf> = wavs(dir)
        .into_iter()
        .filter(|p| !before.contains(p))
        .collect();
    assert_eq!(
        new.len(),
        1,
        "one new file; status {:?}",
        h.state().export_status()
    );
    let out = new.remove(0);
    let kept = dir.join(keep_as);
    std::fs::rename(&out, &kept).unwrap();
    let s: Vec<f64> = hound::WavReader::open(&kept)
        .unwrap()
        .into_samples::<i16>()
        .map(|x| f64::from(x.unwrap()) / 32768.0)
        .collect();
    assert!(!s.is_empty());
    (s.iter().map(|x| x * x).sum::<f64>() / s.len() as f64).sqrt()
}

#[test]
fn export_uses_the_current_stem_mix() {
    // M5-09b, SPEC-DSP-041 AC6: a muted stem is silent in the exported file.
    let d = tempfile::tempdir().unwrap();
    let mut h = scene(d.path(), fake(d.path(), 3));
    split(&mut h);
    let neutral = export_rms(&mut h, d.path(), "neutral.wav");
    assert!(neutral > 0.01, "neutral mix is silent: {neutral}");
    let mut shell = h.state().shell();
    shell.tab = Tab::Stems;
    h.state_mut().set_shell(shell);
    h.step();
    for i in 0..2 {
        h.get_all_by_label_contains("Mute ").nth(i).unwrap().click();
        h.step();
        h.step();
    }
    let muted = export_rms(&mut h, d.path(), "muted.wav");
    // Two of three stems muted leave about a third of the neutral amplitude (the fake stems
    // are round-robin slices of one signal); 0.6x leaves room for the 16-bit stems.
    assert!(muted < neutral * 0.6, "muted {muted} vs neutral {neutral}");
    assert!(muted > neutral * 0.05, "muted {muted} is silent");
}

#[test]
fn a_neutral_stem_mix_exports_like_the_plain_song() {
    // M5-20 (G8): stems all at 0 dB export the same energy as the song itself (+-0.5 dB).
    let d = tempfile::tempdir().unwrap();
    let mut h = scene(d.path(), fake(d.path(), 3));
    let plain = export_rms(&mut h, d.path(), "plain.wav");
    let mut shell = h.state().shell();
    shell.tab = Tab::Stems;
    h.state_mut().set_shell(shell);
    h.step();
    split(&mut h);
    let mixed = export_rms(&mut h, d.path(), "mixed.wav");
    let db = 20.0 * (mixed / plain).log10();
    assert!(db.abs() < 0.5, "neutral stem export {db:.2} dB vs plain");
}

#[test]
fn a_stem_fader_change_reaches_the_session_and_the_row() {
    // M5-20 (G4), AC10: the gain fader sends a gain change; the row shows the new dB.
    for n in [3, 5] {
        let d = tempfile::tempdir().unwrap();
        let mut h = scene(d.path(), fake(d.path(), n));
        split(&mut h);
        let name = h.state().view().aux.stems.as_ref().unwrap().names()[1].clone();
        // The transport has sliders of its own; the stem faders are the last n.
        for _ in 0..3 {
            let sliders: Vec<_> = h.get_all_by_role(egui::accesskit::Role::Slider).collect();
            assert!(sliders.len() >= n);
            sliders[sliders.len() - n + 1].focus();
            h.step();
            h.key_press(egui::Key::ArrowLeft);
            h.step();
            h.step();
        }
        let db = h.state().view().session.stems.get(&name).map(|s| s.gain_db);
        assert!(db.is_some_and(|g| (g + 3.0).abs() < 0.01), "gain {db:?}");
        let _ = h.get_by_label_contains("-3");
    }
}

fn downloading(d: &Path, steps: u32, error: Option<&str>) -> StemsSetup {
    let mut s = fake(d, 3);
    s.backend = Backend::Builtin(DEFAULT_MODEL_ID.to_owned());
    s.fake_download = Some(FakeDownload {
        steps,
        step_ms: 200,
        error: error.map(str::to_owned),
        then: Backend::Fake(3),
    });
    s
}

/// Split stems with a missing model, then Download model.
fn start_download(h: &mut Harness<'static, App>) {
    click(h, "Split stems");
    let end = Instant::now() + Duration::from_secs(30);
    while h.query_by_label_contains("Download model (").is_none() {
        assert!(Instant::now() < end, "no download offer");
        h.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    h.get_by_label_contains("Download model (").click();
    h.step();
    h.step();
}

#[test]
fn download_model_shows_progress_then_starts_the_split() {
    // M5-20 (G5): progress shows, and on completion the split goes on (stems load).
    let d = tempfile::tempdir().unwrap();
    let mut h = scene(d.path(), downloading(d.path(), 5, None));
    start_download(&mut h);
    let _ = h.get_by_label_contains("Downloading");
    until(&mut h, "the stems", |a| stem_count(a) == 3);
}

#[test]
fn cancelling_a_model_download_returns_to_split_stems() {
    let d = tempfile::tempdir().unwrap();
    let mut h = scene(d.path(), downloading(d.path(), 50, None));
    start_download(&mut h);
    let _ = h.get_by_label_contains("Downloading");
    click(&mut h, "Cancel");
    let _ = h.get_by_label("Split stems");
    settle(&mut h, 600);
    assert!(h.query_by_label_contains("Downloading").is_none());
    assert_eq!(stem_count(h.state()), 0);
}

#[test]
fn a_failed_model_download_shows_the_error_as_text() {
    let d = tempfile::tempdir().unwrap();
    let mut h = scene(d.path(), downloading(d.path(), 2, Some("no network")));
    start_download(&mut h);
    let end = Instant::now() + Duration::from_secs(30);
    while h.query_all_by_label_contains("no network").next().is_none() {
        assert!(Instant::now() < end, "no error text");
        h.step();
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(stem_count(h.state()), 0);
    let _ = h.get_by_label_contains("Download model (");
}
