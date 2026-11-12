// SPDX-License-Identifier: GPL-3.0-or-later
//! Loop, tempo-grid and session flags (M2-08a): SPEC-CLI-002, SPEC-CLI-004 AC1,
//! SPEC-SESS-001 AC4 (CLI side), SPEC-EXP-031 AC1. Every run is a subprocess with its own
//! `SLOWDOWN_SESSION_DIR`, so nothing mutates this test process's environment.

#![allow(clippy::unwrap_used)]
use std::path::Path;
use std::process::{Command, Output};

use slowdown_session::{Lookup, Session, Store};

fn run(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_slowdown"))
        .args(args)
        .env_clear()
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("SLOWDOWN_SESSION_DIR", home.join("sessions"))
        .output()
        .unwrap()
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap()
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// A mono 16-bit WAV of `secs` seconds at 8 kHz.
fn sine_wav(path: &Path, secs: u32) {
    let rate = 8000u32;
    let data: Vec<u8> = (0..rate * secs)
        .flat_map(|i| {
            let x = (i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin();
            ((x * 8000.0) as i16).to_le_bytes()
        })
        .collect();
    let mut w = Vec::new();
    w.extend(b"RIFF");
    w.extend((36 + data.len() as u32).to_le_bytes());
    w.extend(b"WAVEfmt ");
    w.extend(16u32.to_le_bytes());
    w.extend([1, 0, 1, 0]);
    w.extend(rate.to_le_bytes());
    w.extend((rate * 2).to_le_bytes());
    w.extend([2, 0, 16, 0]);
    w.extend(b"data");
    w.extend((data.len() as u32).to_le_bytes());
    w.extend(data);
    std::fs::write(path, w).unwrap();
}

struct Fixture {
    home: tempfile::TempDir,
    song: std::path::PathBuf,
}

impl Fixture {
    fn new(secs: u32) -> Self {
        let home = tempfile::tempdir().unwrap();
        let song = home.path().join("in.wav");
        sine_wav(&song, secs);
        Fixture { home, song }
    }
    fn store(&self) -> Store {
        Store::new(self.home.path().join("sessions"))
    }
    fn session(&self) -> Session {
        let Lookup::Found { key } = self.store().lookup(&self.song).unwrap() else {
            panic!("no session stored");
        };
        self.store().open(&key).unwrap().session
    }
    fn run(&self, args: &[&str]) -> Output {
        run(self.home.path(), args)
    }
    fn dry_json(&self, extra: &[&str]) -> serde_json::Value {
        let song = self.song.to_str().unwrap();
        let mut a = vec![
            "--json",
            "render",
            song,
            "-o",
            self.home.path().to_str().unwrap(),
        ];
        a.extend(["--dry-run"]);
        a.extend(extra);
        let o = self.run(&a);
        assert_eq!(code(&o), 0, "{}", err(&o));
        serde_json::from_slice(&o.stdout).unwrap()
    }
}

#[test]
fn spec_cli_004_ac1_save_round_trip_and_precedence() {
    let f = Fixture::new(4);
    let (song, out) = (f.song.to_str().unwrap(), f.home.path().join("out.wav"));
    let out = out.to_str().unwrap();
    let o = f.run(&[
        "render",
        song,
        "-o",
        out,
        "-s",
        "50%",
        "-p",
        "-2",
        "--bpm",
        "90",
        "--beats-per-bar",
        "3",
        "--snap",
        "bar",
        "--loop",
        "0.5-3.5",
        "--gap",
        "1b",
        "--pre-roll",
        "0.5",
        "--count-in",
        "2",
        "--save",
    ]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let s = f.session();
    assert_eq!((s.playback.speed, s.playback.pitch_semitones), (0.5, -2));
    let t = s.tempo.as_ref().unwrap();
    assert_eq!((t.bpm, t.beats_per_bar, t.snap), (90.0, 3, true));
    assert_eq!(t.extra["snap_unit"], "bar");
    let l = s.temp_loop.as_ref().unwrap();
    assert!(l.beat_timed && l.a < l.b, "snapped to whole bars: {l:?}");
    assert_eq!((l.a, l.b), (0.0, 4.0), "whole bars of 2 s");
    // --loop renders one pass of the region: 4 s at 50 % is 8 s = 64000 frames.
    let frames = (std::fs::metadata(out).unwrap().len() - 44) / 2;
    assert_eq!(frames, 64_000);
    let p = &s.practice;
    assert_eq!((p.pre_roll_s, p.count_in_beats), (0.5, 2));
    assert!((p.gap_s - 60.0 / 90.0).abs() < 1e-9);

    // Session beats the default; a flag beats the session for this run only.
    assert_eq!(f.dry_json(&[])["speed_percent"], 50.0);
    assert_eq!(f.dry_json(&["-s", "80%"])["speed_percent"], 80.0);
    assert_eq!(f.dry_json(&[])["speed_percent"], 50.0, "flag was not saved");
    // The session also beats the config file.
    let cfg = f.home.path().join("c.toml");
    std::fs::write(&cfg, "[defaults]\nspeed = \"90%\"\n").unwrap();
    let v = f.dry_json(&["--config", cfg.to_str().unwrap()]);
    assert_eq!(v["speed_percent"], 50.0);
}

#[test]
fn spec_cli_002_no_session_never_touches_the_store() {
    let f = Fixture::new(2);
    let (song, out) = (f.song.to_str().unwrap(), f.home.path().join("o.wav"));
    let o = f.run(&[
        "--no-session",
        "render",
        song,
        "-o",
        out.to_str().unwrap(),
        "-s",
        "60%",
        "--save",
    ]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    assert!(!f.home.path().join("sessions").exists());
    let o = f.run(&["--no-session", "--session", "abcd", "info", song]);
    assert_eq!(code(&o), 2, "--session conflicts with --no-session");
}

#[test]
fn spec_cli_002_session_key_and_file() {
    let f = Fixture::new(2);
    let (song, out) = (f.song.to_str().unwrap(), f.home.path().join("o.wav"));
    let out = out.to_str().unwrap();
    let o = f.run(&[
        "--session",
        "mykey",
        "render",
        song,
        "-o",
        out,
        "-s",
        "60%",
        "--save",
    ]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let s = f.store().open("mykey").unwrap().session;
    assert_eq!(s.playback.speed, 0.6);
    assert!(
        f.store()
            .lookup(&f.song)
            .is_ok_and(|l| matches!(l, Lookup::Fresh { .. }))
    );
    let file = f.home.path().join("my.json");
    let file = file.to_str().unwrap();
    let o = f.run(&[
        "--session",
        file,
        "render",
        song,
        "-o",
        out,
        "-y",
        "-s",
        "70%",
        "--save",
    ]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let v: serde_json::Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    assert_eq!(v["playback"]["speed"], 0.7);
}

#[test]
fn name_fields_marker_loop_and_n() {
    let f = Fixture::new(4);
    let mut s = Session::default();
    s.add_marker(1.0, 4.0, Some("verse"));
    s.save_loop(2.0, 3.0, 4.0, Some("lick"), None, false);
    f.store()
        .save_for(&f.song, &slowdown_session::fast_id(&f.song).unwrap(), &s)
        .unwrap();
    let t = "{stem}_{marker}_{loop}_{n}.{ext}";
    let v = f.dry_json(&["--loop", "@lick", "--name-template", t]);
    let name = Path::new(v["output"].as_str().unwrap())
        .file_name()
        .unwrap()
        .to_owned();
    assert_eq!(name, "in_verse_lick_1.wav");
    let v = f.dry_json(&["--loop", "2.5-3", "--name-template", t]);
    let name = Path::new(v["output"].as_str().unwrap())
        .file_name()
        .unwrap()
        .to_owned();
    assert_eq!(name, "in_verse_2.5-3.0_1.wav");
    let v = f.dry_json(&["--name-template", t]);
    let name = Path::new(v["output"].as_str().unwrap())
        .file_name()
        .unwrap()
        .to_owned();
    assert_eq!(name, "in___1.wav", "no marker before the start, no loop");
}

#[test]
fn spec_sess_001_ac4_changed_file_warns_and_relinks_only_with_the_flag() {
    let f = Fixture::new(2);
    let key = slowdown_session::fast_id(&f.song).unwrap();
    let mut s = Session::default();
    s.playback.speed = 0.7;
    f.store().save_for(&f.song, &key, &s).unwrap();
    sine_wav(&f.song, 3); // the file changed: new content key

    let (song, out) = (f.song.to_str().unwrap(), f.home.path().join("o.wav"));
    let o = f.run(&[
        "--json",
        "render",
        song,
        "-o",
        out.to_str().unwrap(),
        "--dry-run",
    ]);
    assert!(err(&o).contains("--relink"), "{}", err(&o));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["speed_percent"], 100.0, "old session not reused");

    let o = f.run(&["--relink", "render", song, "-o", out.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    assert!(!err(&o).contains("warning"), "{}", err(&o));
    assert_eq!(f.session().playback.speed, 0.7, "moved to the new key");
    assert!(
        f.store()
            .open(&key)
            .is_ok_and(|o| o.status == slowdown_session::Status::Fresh)
    );
}

#[test]
fn loop_and_grid_flag_errors_exit_2() {
    let f = Fixture::new(2);
    let song = f.song.to_str().unwrap();
    let bad: &[&[&str]] = &[
        &["--loop", "1"],
        &["--loop", "x-y"],
        &["--beats-per-loop", "4"],
        &["--loop", "1", "--beats-per-loop", "4"],
        &["--snap", "bar"],
        &["--downbeat", "1"],
        &["--gap", "1b"],
        &["--gap", "-1"],
        &["--pre-roll", "soon"],
        &["--bpm", "abc"],
        &["--loop", "1-2", "--range", "0-1"],
        &["--snap", "weird"],
    ];
    for extra in bad {
        let mut a = vec!["render", song, "--dry-run"];
        a.extend(*extra);
        assert_eq!(code(&f.run(&a)), 2, "{extra:?}");
    }
    // Without --save, values render cannot apply yet are refused.
    for extra in [["--gap", "1"], ["--pre-roll", "1"], ["--count-in", "1"]] {
        let o = f.run(&[
            "render",
            song,
            "-o",
            f.home.path().join("x.wav").to_str().unwrap(),
            extra[0],
            extra[1],
        ]);
        assert_eq!(code(&o), 2, "{extra:?}");
    }
}

#[test]
fn spec_cli_013_session_set_and_show_snapshots() {
    let f = Fixture::new(4);
    let song = f.song.to_str().unwrap();
    let show = |json: bool| {
        let mut a = vec!["session", "show", song];
        if json {
            a.insert(0, "--json");
        }
        let o = f.run(&a);
        assert_eq!(code(&o), 0, "{}", err(&o));
        String::from_utf8(o.stdout).unwrap()
    };
    assert_eq!(show(false), "no session stored\n");
    let o = f.run(&[
        "session",
        "set",
        song,
        "speed=70%",
        "pitch=-2st+15c",
        "quality=fast",
        "bpm=120",
        "beats-per-bar=3",
        "snap=bar",
        "loop=0.5-3.5",
        "gap=1b",
        "pre-roll=0.5",
        "count-in=2",
    ]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    insta::assert_snapshot!("session_show_text", show(false));
    insta::assert_snapshot!("session_show_json", show(true));
    // The render flags see the stored values.
    let v = f.dry_json(&[]);
    assert_eq!(
        (v["speed_percent"].as_f64(), v["pitch_cents"].as_f64()),
        (Some(70.0), Some(-185.0))
    );
    // `loop=none` clears the loop and keeps the rest.
    let o = f.run(&["session", "set", song, "loop=none"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    assert!(show(false).contains("Loop:     none"));
    assert!(show(false).contains("Speed:    70.0%"));
}

#[test]
fn spec_cli_013_ac1_set_rejects_unknown_keys_and_bad_values_with_exit_2() {
    let f = Fixture::new(2);
    let song = f.song.to_str().unwrap();
    for pair in [
        "colour=red",
        "speed",
        "speed=fast",
        "pitch=high",
        "quality=ultra",
        "snap=weird",
        "bpm=abc",
        "loop=5",
        "gap=-1",
        "snap=bar",
        "count-in=-1",
    ] {
        let o = f.run(&["session", "set", song, pair]);
        assert_eq!(code(&o), 2, "{pair}: {}", err(&o));
    }
    assert!(
        !f.home.path().join("sessions").exists(),
        "nothing was written"
    );
    // Out-of-range values are clamped with a warning, as for the flags.
    let o = f.run(&["session", "set", song, "speed=300%"]);
    assert_eq!(code(&o), 0);
    assert!(err(&o).contains("warning"), "{}", err(&o));
    assert_eq!(f.session().playback.speed, 2.0);
    assert_eq!(code(&f.run(&["--no-session", "session", "show", song])), 2);
    assert_eq!(code(&f.run(&["session", "show", "/nonexistent/x.wav"])), 3);
}

#[test]
fn spec_cli_011_ac1_info_reports_session_status_with_counts() {
    let f = Fixture::new(2);
    let song = f.song.to_str().unwrap();
    let info = |extra: &[&str]| {
        let mut a = vec!["--json"];
        a.extend(extra);
        a.extend(["info", song]);
        let o = f.run(&a);
        assert_eq!(code(&o), 0, "{}", err(&o));
        serde_json::from_slice::<serde_json::Value>(&o.stdout).unwrap()["session"].clone()
    };
    assert_eq!(
        info(&[]),
        serde_json::json!({"status": "none", "loops": 0, "markers": 0})
    );
    let mut s = Session::default();
    s.add_marker(0.5, 2.0, Some("a"));
    s.add_marker(1.0, 2.0, Some("b"));
    s.save_loop(0.1, 0.9, 2.0, Some("lick"), None, false);
    f.store()
        .save_for(&f.song, &slowdown_session::fast_id(&f.song).unwrap(), &s)
        .unwrap();
    assert_eq!(
        info(&[]),
        serde_json::json!({"status": "stored", "loops": 1, "markers": 2})
    );
    assert_eq!(info(&["--no-session"])["status"], "none");
    let o = f.run(&["info", song]);
    assert!(String::from_utf8_lossy(&o.stdout).contains("stored (1 loops, 2 markers)"));
}
