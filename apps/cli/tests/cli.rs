// SPDX-License-Identifier: GPL-3.0-or-later
//! CLI integration tests: help snapshots, exit codes, flags, `info`, config precedence.

#![allow(clippy::unwrap_used)]
use std::path::Path;
use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    let home = tempfile::tempdir().unwrap();
    run_in(home.path(), args)
}

/// Runs with an isolated HOME / XDG so the user's real config is never read.
fn run_in(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_slowdown"))
        .args(args)
        .env_clear()
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_DATA_HOME", home.join("data"))
        .output()
        .unwrap()
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap()
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

#[test]
fn help_snapshots() {
    for (name, args) in [
        ("top", vec!["--help"]),
        ("info", vec!["info", "--help"]),
        ("render", vec!["render", "--help"]),
    ] {
        let o = run(&args);
        assert_eq!(code(&o), 0);
        insta::assert_snapshot!(format!("help_{name}"), out(&o));
    }
}

#[test]
fn version_works_and_export_is_an_alias() {
    assert_eq!(code(&run(&["--version"])), 0);
    assert_eq!(
        out(&run(&["export", "--help"])),
        out(&run(&["render", "--help"]))
    );
}

#[test]
fn help_has_no_vendor_names() {
    let text =
        out(&run(&["render", "--help"])).to_lowercase() + &out(&run(&["--help"])).to_lowercase();
    for bad in ["amazing slow", "roni", "clone"] {
        assert!(!text.contains(bad));
    }
}

#[test]
fn usage_errors_exit_2() {
    for args in [
        &["bogus"][..],
        &[][..],
        &["info"][..],
        &["info", "--nope", "x"][..],
        &["render", "in.wav"][..],
        &["--quality", "medium", "info", "x"][..],
        &["render", "in.wav", "-o", "o.wav", "--speed", "fast"][..],
        &["render", "in.wav", "-o", "o.wav", "--pitch", "high"][..],
        &["render", "in.wav", "-o", "o.wav", "--from", "??"][..],
        &["--config", "/nonexistent/c.toml", "info", "x"][..],
    ] {
        assert_eq!(code(&run(args)), 2, "{args:?}");
    }
}

#[test]
fn missing_input_exits_3() {
    let o = run(&["info", "/nonexistent/song.wav"]);
    assert_eq!(code(&o), 3, "{}", err(&o));
}

#[test]
fn undecodable_input_exits_4() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("junk.wav");
    std::fs::write(&p, b"this is not audio at all, not even close").unwrap();
    let o = run(&["info", p.to_str().unwrap()]);
    assert_eq!(code(&o), 4, "{}", err(&o));
}

#[test]
fn render_is_not_implemented_yet() {
    // M1-11b replaces this with real render tests.
    let o = run(&["render", "in.wav", "-o", "out.wav", "--speed", "70%"]);
    assert_eq!(code(&o), 1);
    assert!(err(&o).contains("not implemented"));
}

#[test]
fn out_of_range_values_are_clamped_with_a_warning() {
    let o = run(&[
        "render", "in.wav", "-o", "o.wav", "--speed", "300%", "--pitch", "+30st",
    ]);
    let e = err(&o);
    assert_eq!(code(&o), 1, "clamping is not a usage error: {e}");
    assert_eq!(e.matches("warning").count(), 2, "{e}");
    assert!(e.contains("speed") && e.contains("pitch"), "{e}");
    // -q silences them.
    let o = run(&["-q", "render", "in.wav", "-o", "o.wav", "--speed", "300%"]);
    assert!(!err(&o).contains("warning"));
}

#[test]
fn flags_accepts_processing_aliases_and_hyphen_pitch() {
    let o = run(&[
        "render",
        "in.wav",
        "-o",
        "o.wav",
        "-s",
        "0.7",
        "-p",
        "-2st+15c",
        "--ss",
        "1:23.5",
        "--to",
        "end",
        "--loop",
        "@verse",
        "--pre-roll",
        "1.5",
        "--gap",
        "0.5",
        "--count-in",
        "4",
        "--beats-per-loop",
        "8",
        "--bypass",
        "--quality",
        "fast",
        "--progress",
        "never",
        "--no-color",
        "-vv",
        "--json",
    ]);
    assert_eq!(code(&o), 1, "parsed fine, then render stub: {}", err(&o));
    assert!(!err(&o).contains("warning"));
}

#[test]
fn config_file_flag_and_precedence() {
    let home = tempfile::tempdir().unwrap();
    let cfg = home.path().join("c.toml");
    std::fs::write(&cfg, "[defaults]\nspeed = \"80%\"\nbogus_key = 1\n").unwrap();
    let o = run_in(
        home.path(),
        &[
            "--config",
            cfg.to_str().unwrap(),
            "info",
            "/nonexistent.wav",
        ],
    );
    // Unknown key warns but does not fail; the failure is the missing file.
    assert_eq!(code(&o), 3);
    assert!(err(&o).contains("bogus_key"), "{}", err(&o));

    // An invalid flag beats a valid file value: usage error.
    let o = run_in(
        home.path(),
        &[
            "--config",
            cfg.to_str().unwrap(),
            "render",
            "a",
            "-o",
            "b",
            "--speed",
            "x",
        ],
    );
    assert_eq!(code(&o), 2);
}

#[test]
fn default_config_location_is_read_from_xdg() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("config/slowdown");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("config.toml"), "[defaults]\nmystery = 1\n").unwrap();
    let o = run_in(home.path(), &["info", "/nonexistent.wav"]);
    assert!(err(&o).contains("mystery"), "{}", err(&o));
}

#[test]
fn info_json_for_generated_fixture() {
    let Some(path) = slowdown_testkit::fixture("wav16") else {
        eprintln!("skipping: fixtures unavailable (set SLOWDOWN_REQUIRE_FIXTURES=1 to fail)");
        return;
    };
    let o = run(&["--json", "info", path.to_str().unwrap()]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let mut v: serde_json::Value = serde_json::from_str(&out(&o)).unwrap();
    assert_eq!(v["schema"], 1);
    v["file"] = "<fixture>".into();
    insta::assert_json_snapshot!("info_json", v);

    // Several files give an array.
    let p = path.to_str().unwrap();
    let o = run(&["info", "--json", p, p]);
    let v: serde_json::Value = serde_json::from_str(&out(&o)).unwrap();
    assert_eq!(v.as_array().map(Vec::len), Some(2));

    // Text form mentions the essentials.
    let t = out(&run(&["info", p]));
    assert!(
        t.contains("Sample rate: 48000 Hz") && t.contains("Session:     none"),
        "{t}"
    );
}
