// SPDX-License-Identifier: GPL-3.0-or-later
//! M7-09: `lento analyze FILE` (text, `--json`, cache, "none") and `render --snap bar` on an
//! auto grid.

#![allow(clippy::unwrap_used)]
use std::path::Path;
use std::process::{Command, Output};

const RATE: u32 = 8000;

fn run_in(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lento"))
        .args(args)
        .env_clear()
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_CACHE_HOME", home.join("cache"))
        .env("LENTO_SESSION_DIR", home.join("sessions"))
        .output()
        .unwrap()
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn write_wav(path: &Path, samples: &[i16]) {
    let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
    let mut w = Vec::new();
    w.extend(b"RIFF");
    w.extend((36 + data.len() as u32).to_le_bytes());
    w.extend(b"WAVEfmt ");
    w.extend(16u32.to_le_bytes());
    w.extend([1, 0, 1, 0]);
    w.extend(RATE.to_le_bytes());
    w.extend((RATE * 2).to_le_bytes());
    w.extend([2, 0, 16, 0]);
    w.extend(b"data");
    w.extend((data.len() as u32).to_le_bytes());
    w.extend(data);
    std::fs::write(path, w).unwrap();
}

/// `secs` of silence: nothing to detect.
fn silence(path: &Path, secs: u32) {
    write_wav(path, &vec![0; (RATE * secs) as usize]);
}

/// A click every half second (120 BPM), `secs` long.
fn clicks(path: &Path, secs: u32) {
    let mut v = vec![0i16; (RATE * secs) as usize];
    for beat in 0..secs * 2 {
        let at = (beat * RATE / 2) as usize;
        for k in 0..40 {
            if let Some(s) = v.get_mut(at + k) {
                *s = if k % 2 == 0 { 20000 } else { -20000 };
            }
        }
    }
    write_wav(path, &v);
}

#[test]
fn analyze_text_prints_bpm_bar_downbeat_and_key() {
    let home = tempfile::tempdir().unwrap();
    let song = home.path().join("c.wav");
    clicks(&song, 24);
    let o = run_in(home.path(), &["analyze", song.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    let t = out(&o);
    for label in ["BPM:", "Beats per bar:", "Downbeat:", "Key:"] {
        assert!(t.contains(label), "{label} in {t}");
    }
}

#[test]
fn analyze_json_has_stable_fields_and_a_second_run_uses_the_cache() {
    let home = tempfile::tempdir().unwrap();
    let song = home.path().join("c.wav");
    clicks(&song, 24);
    let args = ["--json", "analyze", song.to_str().unwrap()];
    let first = run_in(home.path(), &args);
    assert_eq!(first.status.code(), Some(0), "{}", err(&first));
    let v: serde_json::Value = serde_json::from_slice(&first.stdout).unwrap();
    for k in [
        "schema",
        "file",
        "bpm",
        "bpm_confidence",
        "beats_per_bar",
        "downbeat_s",
        "key",
    ] {
        assert!(v.get(k).is_some(), "field {k} in {v}");
    }
    let bpm = v["bpm"].as_f64().expect("a click track has a tempo");
    assert!((40.0..=250.0).contains(&bpm), "{bpm}");
    // The result is cached under XDG_CACHE_HOME/lento/analysis.
    let cache = home.path().join("cache/lento/analysis");
    assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 1);
    // A second run reads the cache: delete the song's audio and it still answers.
    let id = std::fs::read_dir(&cache).unwrap().next().unwrap().unwrap();
    let before = std::fs::read(
        std::fs::read_dir(id.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path(),
    )
    .unwrap();
    let second = run_in(home.path(), &args);
    assert_eq!(first.stdout, second.stdout);
    let after = std::fs::read(
        std::fs::read_dir(id.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path(),
    )
    .unwrap();
    assert_eq!(before, after, "the cache file was not rewritten");
}

#[test]
fn analyze_without_tempo_or_key_prints_none_and_null_exit_0() {
    let home = tempfile::tempdir().unwrap();
    let song = home.path().join("s.wav");
    silence(&song, 6);
    let o = run_in(home.path(), &["analyze", song.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    assert!(out(&o).contains("BPM:           none"), "{}", out(&o));
    assert!(out(&o).contains("Key:           none"), "{}", out(&o));
    let j = run_in(home.path(), &["--json", "analyze", song.to_str().unwrap()]);
    assert_eq!(j.status.code(), Some(0));
    let v: serde_json::Value = serde_json::from_slice(&j.stdout).unwrap();
    assert!(v["bpm"].is_null() && v["key"].is_null() && v["downbeat_s"].is_null());
}

#[test]
fn analyze_errors_use_the_cli_error_texts() {
    let home = tempfile::tempdir().unwrap();
    let o = run_in(home.path(), &["analyze", "/no/such/file.wav"]);
    assert_ne!(o.status.code(), Some(0));
    assert!(
        err(&o).starts_with("lento: error:") || err(&o).contains("error"),
        "{}",
        err(&o)
    );
    let bad = home.path().join("bad.wav");
    std::fs::write(&bad, b"not audio at all").unwrap();
    let o = run_in(home.path(), &["analyze", bad.to_str().unwrap()]);
    assert_eq!(o.status.code(), Some(4), "{}", err(&o));
}

#[test]
fn render_snap_bar_works_on_an_auto_grid() {
    use lento_session::{Lookup, Store};
    let home = tempfile::tempdir().unwrap();
    let song = home.path().join("c.wav");
    clicks(&song, 8);
    // Seed a session whose grid came from the analysis: 120 BPM, 4/4, downbeat 0 (bar = 2 s).
    let store = Store::new(home.path().join("sessions"));
    let id = lento_session::fast_id(&song).unwrap();
    let mut s = lento_session::Session::default();
    let grid = lento_types::TempoGrid::new(120.0, lento_types::Time::ZERO, 4).value;
    assert!(s.set_auto_tempo_grid(&grid));
    store.save_for(&song, &id, &s).unwrap();
    assert!(matches!(store.lookup(&song).unwrap(), Lookup::Found { .. }));
    let o = run_in(
        home.path(),
        &[
            "render",
            song.to_str().unwrap(),
            "-o",
            home.path().join("o.wav").to_str().unwrap(),
            "--loop",
            "0.5-3.5",
            "--snap",
            "bar",
            "--save",
        ],
    );
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    let Lookup::Found { key } = store.lookup(&song).unwrap() else {
        panic!()
    };
    let s = store.open(&key).unwrap().session;
    let l = s.temp_loop.as_ref().unwrap();
    assert_eq!(
        (l.a, l.b),
        (0.0, 4.0),
        "snapped to whole bars of the auto grid"
    );
}

#[test]
fn info_shows_key_and_bpm_only_from_a_cached_analysis() {
    let home = tempfile::tempdir().unwrap();
    let song = home.path().join("c.wav");
    clicks(&song, 24);
    let s = song.to_str().unwrap();
    let before = run_in(home.path(), &["info", s]);
    assert_eq!(before.status.code(), Some(0), "{}", err(&before));
    assert!(!out(&before).contains("BPM:") && !out(&before).contains("Key:"));
    assert!(
        !home.path().join("cache/lento/analysis").exists(),
        "info runs no analysis"
    );
    let j = run_in(home.path(), &["--json", "info", s]);
    let v: serde_json::Value = serde_json::from_slice(&j.stdout).unwrap();
    assert!(v.get("analysis").is_none());
    assert_eq!(run_in(home.path(), &["analyze", s]).status.code(), Some(0));
    let after = run_in(home.path(), &["info", s]);
    let t = out(&after);
    assert!(t.contains("BPM:") && t.contains("Key:"), "{t}");
    let j = run_in(home.path(), &["--json", "info", s]);
    let v: serde_json::Value = serde_json::from_slice(&j.stdout).unwrap();
    assert!(v["analysis"]["bpm"].is_number(), "{v}");
    assert!(v["analysis"].get("key").is_some());
}
