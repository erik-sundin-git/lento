// SPDX-License-Identifier: GPL-3.0-or-later
//! Q10: the stems panel and mixer strip presenter on a real engine (null audio backend) with
//! fake separators, the key label text, and the snapshots of the strip and the key label.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use lento_audio_out::{NullOutput, SystemClock};
use lento_control::i18n::{I18n, with_scoped};
use lento_control::stems::{Backend, Cache, ProfileInfo};
use lento_engine::{AudioPlayback, Engine, EngineConfig};
use lento_gui::player::{Player, Setup};
use lento_gui::stems::{self, StemsSetup};
use lento_gui::worker::Done;

use crate::snapshot::assert_snapshot;

struct Rig {
    player: Player,
    done: Receiver<Done>,
}

impl Rig {
    fn new(dir: &Path, backend: Backend, analysis: bool) -> Self {
        let clock = Arc::new(SystemClock::default());
        let pb = AudioPlayback::new(NullOutput::new(clock)).expect("null playback");
        let (engine, events) = Engine::with_playback(EngineConfig::default(), pb).expect("engine");
        let (tx, done) = mpsc::channel();
        let setup = Setup {
            store: None,
            analysis_cache: analysis.then(|| dir.join("analysis")),
            ..Default::default()
        };
        let mut player = Player::new(engine, events, setup, move |d| {
            let _ = tx.send(d);
        });
        player.set_stems_setup(StemsSetup {
            cache: Some(Cache::at(dir.join("stems"))),
            models: None,
            backends: vec![backend],
            profiles: vec![ProfileInfo {
                backend: Backend::FakeNested(2),
                model: "fake-nested",
                label: "Fake second pass".into(),
                hint: None,
            }],
            fake_download: None,
        });
        Rig { player, done }
    }

    fn until(&mut self, what: &str, f: impl Fn(&Player) -> bool) {
        let end = Instant::now() + Duration::from_secs(30);
        loop {
            while let Ok(d) = self.done.try_recv() {
                self.player.done(d);
            }
            self.player.tick(Instant::now());
            if f(&self.player) {
                return;
            }
            assert!(Instant::now() < end, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Opens `song` and waits until it is fully decoded (the split needs that).
    fn open(&mut self, song: PathBuf) {
        self.player.open(song);
        self.until("decoded", |p| {
            p.engine().song_pcm().is_some_and(|c| c.is_complete())
        });
    }
}

fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("lento-gui-q10-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("temp dir");
    d
}

/// A mono 8 kHz WAV of `secs` seconds; with `chord`, a C major triad (C4 E4 G4).
fn wav(dir: &Path, secs: u32, chord: bool) -> PathBuf {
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
        let s = if chord {
            [261.63, 329.63, 392.0]
                .iter()
                .map(|f| (std::f64::consts::TAU * f * t).sin())
                .sum::<f64>()
                * 3000.0
        } else {
            f64::from((i % 80) as i16 - 40) * 100.0
        };
        w.write_sample(s as i16).expect("sample");
    }
    w.finalize().expect("finish wav");
    p
}

fn names(p: &Player) -> Vec<String> {
    stems::rows(p.view()).into_iter().map(|r| r.name).collect()
}

fn split_fake(r: &mut Rig) {
    assert!(stems::apply(&mut r.player, "split", 0, 0.0));
    assert!(r.player.stems_state().busy, "the split shows as running");
    r.until("stems loaded", |p| !stems::rows(p.view()).is_empty());
}

#[test]
fn ac1_split_shows_progress_then_loads_the_stems() {
    let dir = temp_dir("split");
    let mut r = Rig::new(&dir, Backend::Fake(3), false);
    r.open(wav(&dir, 6, false));
    assert!(
        r.player.stems_state().loaded.is_none(),
        "nothing cached yet"
    );
    split_fake(&mut r);
    assert_eq!(names(&r.player), ["stem1", "stem2", "stem3"]);
    let s = r.player.stems_state();
    assert!(!s.busy && s.error.is_none());
    assert_eq!(
        s.loaded.as_ref().map(|l| l.1),
        Some(false),
        "a fresh split is not from the cache"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn ac1_cancel_stops_a_running_split_and_loads_nothing() {
    let dir = temp_dir("cancel");
    let mut r = Rig::new(&dir, Backend::FakeSlow(3, 250), false);
    r.open(wav(&dir, 6, false));
    assert!(stems::apply(&mut r.player, "split", 0, 0.0));
    r.until("splitting", |p| p.stems_state().progress > 0.0);
    assert!(stems::apply(&mut r.player, "cancel", 0, 0.0));
    assert!(!r.player.stems_state().busy);
    let end = Instant::now() + Duration::from_millis(1500);
    r.until("quiet", |_| Instant::now() >= end);
    assert!(
        names(&r.player).is_empty(),
        "a cancelled split loads nothing"
    );
    assert!(r.player.stems_state().error.is_none());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn ac1_cached_stems_load_when_the_song_is_opened_again() {
    let dir = temp_dir("cached");
    let song = wav(&dir, 6, false);
    {
        let mut r = Rig::new(&dir, Backend::Fake(3), false);
        r.open(song.clone());
        split_fake(&mut r);
    }
    let mut r = Rig::new(&dir, Backend::Fake(3), false);
    r.open(song);
    r.until("stems from the cache", |p| {
        !stems::rows(p.view()).is_empty()
    });
    assert_eq!(names(&r.player).len(), 3);
    assert_eq!(
        r.player.stems_state().loaded.as_ref().map(|l| l.1),
        Some(true)
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn ac1_one_stem_can_be_split_again_and_its_children_nest() {
    let dir = temp_dir("resplit");
    let mut r = Rig::new(&dir, Backend::Fake(3), false);
    r.open(wav(&dir, 6, false));
    split_fake(&mut r);
    assert!(stems::apply(&mut r.player, "resplit", 0, 0.0));
    assert_eq!(r.player.stems_state().resplit.as_deref(), Some("stem1"));
    r.until("second pass", |p| names(p).len() == 5);
    assert_eq!(
        names(&r.player),
        ["stem1", "stem1/child1", "stem1/child2", "stem2", "stem3"]
    );
    let depths: Vec<usize> = stems::rows(r.player.view())
        .iter()
        .map(|r| r.depth)
        .collect();
    assert_eq!(depths, [0, 1, 1, 0, 0]);
    // A second-pass stem cannot be split again; unknown rows and profiles are refused.
    assert!(!stems::apply(&mut r.player, "resplit", 1, 0.0));
    assert!(!stems::apply(&mut r.player, "resplit", 0, 7.0));
    assert!(!stems::apply(&mut r.player, "resplit", 99, 0.0));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn ac2_gain_mute_solo_and_presets_go_through_the_planner_incl_nested() {
    let dir = temp_dir("mix");
    let mut r = Rig::new(&dir, Backend::Fake(3), false);
    r.open(wav(&dir, 6, false));
    split_fake(&mut r);
    assert!(stems::apply(&mut r.player, "resplit", 0, 0.0));
    r.until("second pass", |p| names(p).len() == 5);

    assert!(stems::apply(&mut r.player, "gain", 3, -6.0));
    assert!(stems::apply(&mut r.player, "mute", 0, 0.0));
    assert!(stems::apply(&mut r.player, "solo", 2, 0.0)); // a nested stem
    let rows = stems::rows(r.player.view());
    assert!(
        (rows[3].gain_db + 6.0).abs() < 1e-6,
        "gain {}",
        rows[3].gain_db
    );
    assert!(rows[0].mute && !rows[1].mute);
    assert!(rows[2].solo && rows[2].name == "stem1/child2");
    // Absolute: asking for -6 again changes nothing, below the range clamps to off.
    assert!(stems::apply(&mut r.player, "gain", 3, -6.0));
    assert!(stems::apply(&mut r.player, "gain", 4, -90.0));
    let rows = stems::rows(r.player.view());
    assert!((rows[3].gain_db + 6.0).abs() < 1e-6);
    assert_eq!(rows[4].gain_db, -60.0);

    assert!(stems::apply(&mut r.player, "reset", 0, 0.0));
    let rows = stems::rows(r.player.view());
    assert!(rows.iter().all(|r| !r.mute && !r.solo && r.gain_db == 0.0));
    assert!(!stems::apply(&mut r.player, "gain", 99, 0.0));
    assert!(!stems::apply(&mut r.player, "preset", 0, 99.0));
    assert!(!stems::apply(&mut r.player, "nonsense", 0, 0.0));
    // The rows reach QML as JSON with quoted names.
    let json = stems::rows_json(&rows);
    assert!(json.starts_with("[{\"name\":\"stem1\"") && json.contains("\"stem1/child1\""));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn commands_without_stems_or_setup_are_refused() {
    let dir = temp_dir("none");
    let mut r = Rig::new(&dir, Backend::Fake(3), false);
    assert!(!stems::apply(&mut r.player, "gain", 0, 0.0));
    assert!(!stems::apply(&mut r.player, "mute", 0, 0.0));
    assert!(
        !stems::apply(&mut r.player, "split", 0, 5.0),
        "no such choice"
    );
    assert!(stems::rows(r.player.view()).is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn ac3_the_analysis_gives_the_key_and_the_label_follows_the_pitch() {
    let dir = temp_dir("key");
    let mut r = Rig::new(&dir, Backend::Fake(3), true);
    r.open(wav(&dir, 12, true));
    r.until("key", |p| p.key().is_some());
    let (tonic, minor) = r.player.key().expect("a key");
    assert_eq!((tonic, minor), (0, false), "C major");
    let en = I18n::new("en");
    with_scoped(Arc::new(en), || {
        assert_eq!(stems::key_label(r.player.key(), 0.0), "Key: C major");
        assert_eq!(
            stems::key_label(r.player.key(), 2.0),
            "Key: C major → D major"
        );
    });
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn ac3_key_label_text_en_and_sv() {
    with_scoped(Arc::new(I18n::new("en")), || {
        assert_eq!(stems::key_label(None, 3.0), "");
        assert_eq!(
            stems::key_label(Some((9, true)), -1.0),
            "Key: A minor → G# minor"
        );
        assert_eq!(
            stems::key_label(Some((11, false)), 1.0),
            "Key: B major → C major"
        );
        // An octave is the same key; a shift below half a semitone is none.
        assert_eq!(stems::key_label(Some((0, false)), 12.0), "Key: C major");
        assert_eq!(stems::key_label(Some((0, false)), 0.4), "Key: C major");
    });
    with_scoped(Arc::new(I18n::new("sv")), || {
        assert_eq!(
            stems::key_label(Some((2, true)), 2.0),
            "Tonart: D-moll → E-moll"
        );
        assert_eq!(
            stems::key_label(Some((10, false)), 1.0),
            "Tonart: B-dur → H-dur"
        );
        assert_eq!(
            stems::key_label(Some((11, true)), 1.0),
            "Tonart: H-moll → C-moll"
        );
        assert_eq!(
            stems::key_label(Some((0, false)), -1.0),
            "Tonart: C-dur → H-dur"
        );
        assert_eq!(stems::key_label(Some((10, true)), -12.0), "Tonart: B-moll");
    });
}

#[test]
fn ac3_every_pitch_class_uses_the_localised_note_name() {
    let en = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let sv = [
        "C", "Ciss", "D", "Ess", "E", "F", "Fiss", "G", "Ass", "A", "B", "H",
    ];
    for (lang, notes) in [("en", en), ("sv", sv)] {
        with_scoped(Arc::new(I18n::new(lang)), || {
            for (tonic, note) in (0u8..12).zip(notes) {
                let (major, minor) = if lang == "sv" {
                    (format!("{note}-dur"), format!("{note}-moll"))
                } else {
                    (format!("{note} major"), format!("{note} minor"))
                };
                assert_eq!(stems::key_name(tonic, false), major, "{lang}: {tonic}");
                assert_eq!(stems::key_name(tonic, true), minor, "{lang}: {tonic}");
            }
        });
    }
}

fn root_url() -> String {
    format!(
        "file://{}/tests/gui/qml/stems/StemsRoot.qml",
        env!("CARGO_MANIFEST_DIR")
    )
}

#[test]
fn stem_strip_matches_golden() {
    assert_snapshot("stem_strip", &["--qml", &root_url(), "--item", "strip"]);
}

#[test]
fn key_label_matches_golden() {
    assert_snapshot("key_label", &["--qml", &root_url(), "--item", "key"]);
}

#[test]
fn a_loaded_result_already_queued_is_ignored_after_cancel() {
    let dir = temp_dir("late");
    let mut r = Rig::new(&dir, Backend::Fake(3), false);
    r.open(wav(&dir, 6, false));
    assert!(stems::apply(&mut r.player, "split", 0, 0.0));
    // Collect results without applying them until the stems are queued.
    let mut queued = Vec::new();
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        let d = r
            .done
            .recv_timeout(Duration::from_millis(50))
            .ok()
            .inspect(|d| assert!(!matches!(d, Done::Failed(_))));
        if let Some(d) = d {
            let loaded = matches!(&d, Done::Stems(_, _, stems::Update::Loaded(_)));
            queued.push(d);
            if loaded {
                break;
            }
        }
        assert!(Instant::now() < end, "the split did not finish");
    }
    assert!(stems::apply(&mut r.player, "cancel", 0, 0.0));
    for d in queued {
        r.player.done(d);
    }
    let settle = Instant::now() + Duration::from_millis(300);
    r.until("settled", |_| Instant::now() >= settle);
    assert!(
        names(&r.player).is_empty(),
        "a cancelled split must not load"
    );
    assert!(!r.player.stems_state().busy);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn dropping_a_run_waits_for_its_thread() {
    let dir = temp_dir("join");
    let mut r = Rig::new(&dir, Backend::FakeSlow(3, 250), false);
    r.open(wav(&dir, 6, false));
    let req = stems::Request {
        song: 1,
        run: 1,
        path: dir.join("song.wav"),
        pcm: r.player.engine().song_pcm(),
        setup: r.player.stems_setup().expect("setup").clone(),
        model: None,
        kind: stems::Kind::Split {
            backend: Backend::FakeSlow(3, 250),
            download: false,
        },
    };
    let mut run = stems::Run::start(req);
    let ended = run.ended_flag();
    let end = Instant::now() + Duration::from_secs(20);
    while run
        .poll()
        .0
        .iter()
        .all(|u| !matches!(u.2, stems::Update::Progress(_)))
    {
        assert!(Instant::now() < end, "no progress");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!ended.load(std::sync::atomic::Ordering::SeqCst));
    drop(run);
    assert!(
        ended.load(std::sync::atomic::Ordering::SeqCst),
        "the thread was still running after the drop"
    );
    let _ = std::fs::remove_dir_all(dir);
}

// Q25: model download offer, progress, cancel, failure, and the stem-mix export (egui
// `stems_panel.rs`; the download is a fake, nothing touches the network).

mod q25 {
    use super::*;
    use lento_control::stems::{DEFAULT_MODEL_ID, Models};
    use lento_gui::stems::{FakeDownload, Stage};

    fn rig_missing_model(name: &str, steps: u32, error: Option<&str>) -> (Rig, PathBuf) {
        let dir = temp_dir(name);
        let mut r = Rig::new(&dir, Backend::Fake(3), false);
        r.player.set_stems_setup(StemsSetup {
            cache: Some(Cache::at(dir.join("stems"))),
            models: Some(Models::at(dir.join("models"))),
            backends: vec![Backend::Builtin(DEFAULT_MODEL_ID.to_owned())],
            profiles: vec![],
            fake_download: Some(FakeDownload {
                steps,
                step_ms: 100,
                error: error.map(str::to_owned),
                then: Backend::Fake(3),
            }),
        });
        r.open(wav(&dir, 2, false));
        (r, dir)
    }

    fn offered(r: &mut Rig) {
        assert!(stems::apply(&mut r.player, "split", 0, 0.0));
        r.until("the download offer", |p| {
            p.stems_state().needs_model.is_some()
        });
        assert!(!r.player.stems_state().busy);
        assert!(names(&r.player).is_empty());
    }

    #[test]
    fn a_missing_builtin_model_offers_a_download_not_a_crash() {
        let (mut r, dir) = rig_missing_model("q25-offer", 3, None);
        offered(&mut r);
        let (id, mb) = r.player.stems_state().needs_model.clone().expect("offer");
        assert_eq!(id, DEFAULT_MODEL_ID);
        assert!(mb > 0);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn download_shows_progress_then_starts_the_split() {
        let (mut r, dir) = rig_missing_model("q25-progress", 5, None);
        offered(&mut r);
        assert!(stems::apply(&mut r.player, "download", 0, 0.0));
        r.until("downloading with progress", |p| {
            let s = p.stems_state();
            s.busy && s.stage == Stage::Downloading && s.progress > 0.0
        });
        r.until("stems loaded", |p| names(p).len() == 3);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn cancelling_a_model_download_returns_to_split_without_an_error() {
        let (mut r, dir) = rig_missing_model("q25-cancel", 50, None);
        offered(&mut r);
        assert!(stems::apply(&mut r.player, "download", 0, 0.0));
        r.until("downloading", |p| {
            p.stems_state().stage == Stage::Downloading
        });
        assert!(stems::apply(&mut r.player, "cancel", 0, 0.0));
        assert!(!r.player.stems_state().busy);
        let end = Instant::now() + Duration::from_millis(600);
        while Instant::now() < end {
            r.until("tick", |_| true);
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(names(&r.player).is_empty());
        assert!(r.player.stems_state().error.is_none());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_failed_model_download_shows_its_text_and_offers_the_download_again() {
        let (mut r, dir) = rig_missing_model("q25-fail", 2, Some("no network"));
        offered(&mut r);
        assert!(stems::apply(&mut r.player, "download", 0, 0.0));
        r.until("the error", |p| {
            p.stems_state()
                .error
                .as_deref()
                .is_some_and(|e| e.contains("no network"))
        });
        assert!(!r.player.stems_state().busy);
        assert!(r.player.stems_state().needs_model.is_some());
        assert!(names(&r.player).is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Exports the song as WAV and returns the RMS, keeping the file as `keep`.
    fn export_rms(r: &mut Rig, dir: &Path, keep: &str) -> f64 {
        let before = r.player.export_report().finished;
        r.player
            .start_export(&lento_gui::export::opts(0, 0, 1), true)
            .expect("start");
        r.until("export done", |p| p.export_report().finished > before);
        let out: Vec<_> = std::fs::read_dir(dir)
            .expect("dir")
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.extension().is_some_and(|e| e == "wav")
                    && p.file_name().is_some_and(|n| n != "song.wav" && n != keep)
                    && !p.to_string_lossy().contains("kept-")
            })
            .collect();
        assert_eq!(
            out.len(),
            1,
            "{out:?}; {}",
            r.player.export_report().message
        );
        let kept = dir.join(format!("kept-{keep}"));
        std::fs::rename(&out[0], &kept).expect("rename");
        let s: Vec<f64> = hound::WavReader::open(&kept)
            .expect("wav")
            .into_samples::<i16>()
            .map(|x| f64::from(x.expect("sample")) / 32768.0)
            .collect();
        assert!(!s.is_empty());
        (s.iter().map(|x| x * x).sum::<f64>() / s.len() as f64).sqrt()
    }

    #[test]
    fn export_uses_the_current_stem_mix() {
        let dir = temp_dir("q25-export");
        let mut r = Rig::new(&dir, Backend::Fake(3), false);
        r.open(wav(&dir, 2, true));
        let plain = export_rms(&mut r, &dir, "plain.wav");
        split_fake(&mut r);
        let neutral = export_rms(&mut r, &dir, "neutral.wav");
        assert!(neutral > 0.01, "silent: {neutral}");
        let db = 20.0 * (neutral / plain).log10();
        assert!(db.abs() < 0.5, "neutral stem export {db:.2} dB vs plain");
        assert!(stems::apply(&mut r.player, "mute", 0, 0.0));
        assert!(stems::apply(&mut r.player, "mute", 1, 0.0));
        let muted = export_rms(&mut r, &dir, "muted.wav");
        assert!(muted < neutral * 0.6, "muted {muted} vs neutral {neutral}");
        assert!(muted > neutral * 0.05, "muted {muted} is silent");
        let _ = std::fs::remove_dir_all(dir);
    }
}
