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
    Command::new(env!("CARGO_BIN_EXE_lento"))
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
    // The names live in docs/legal/forbidden-names.txt (CLAUDE.md rule 2).
    let list = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/legal/forbidden-names.txt"),
    )
    .unwrap();
    let names = list
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(|l| l.strip_prefix("word:").unwrap_or(l).trim().to_lowercase());
    for bad in names.chain(std::iter::once("clone".to_string())) {
        assert!(!text.contains(&bad), "{bad}");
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
fn out_of_range_values_are_clamped_with_a_warning() {
    let dir = tempfile::tempdir().unwrap();
    let (i, out_file) = (dir.path().join("in.wav"), dir.path().join("o.wav"));
    sine_wav(&i, 1);
    let (i, o) = (i.to_str().unwrap(), out_file.to_str().unwrap());
    let r = run(&["render", i, "-o", o, "--speed", "300%", "--pitch", "+30st"]);
    let e = err(&r);
    assert_eq!(code(&r), 0, "clamping is not a usage error: {e}");
    assert_eq!(e.matches("warning").count(), 2, "{e}");
    assert!(e.contains("speed") && e.contains("pitch"), "{e}");
    // -q silences them.
    let r = run(&["-q", "render", i, "-o", o, "-y", "--speed", "300%"]);
    assert_eq!(code(&r), 0);
    assert!(!err(&r).contains("warning"));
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
    assert_eq!(
        code(&o),
        2,
        "parsed fine, then --loop with --from refused: {}",
        err(&o)
    );
    assert!(err(&o).contains("--loop cannot be combined"), "{}", err(&o));
    assert!(!err(&o).contains("warning"));
}

#[test]
fn explicit_config_file_warns_on_unknown_keys_and_flags_are_validated() {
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
    let dir = home.path().join("config/lento");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("config.toml"), "[defaults]\nmystery = 1\n").unwrap();
    let o = run_in(home.path(), &["info", "/nonexistent.wav"]);
    assert!(err(&o).contains("mystery"), "{}", err(&o));
}

#[test]
fn info_json_for_generated_fixture() {
    let Some(path) = lento_testkit::fixture("wav16") else {
        eprintln!("skipping: fixtures unavailable (set LENTO_REQUIRE_FIXTURES=1 to fail)");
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

/// A tiny valid mono 16-bit WAV (0.5 s of silence), so these tests need no fixtures.
fn tiny_wav(path: &Path) {
    let rate = 8000u32;
    let data = vec![0u8; (rate / 2 * 2) as usize];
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

#[test]
fn info_json_all_failed_prints_no_json() {
    let o = run(&["info", "--json", "/nonexistent/a.wav", "/nonexistent/b.wav"]);
    assert_eq!(code(&o), 3);
    assert_eq!(out(&o), "");
}

#[test]
fn info_json_partial_failure_keeps_array_aligned() {
    let dir = tempfile::tempdir().unwrap();
    let good = dir.path().join("ok.wav");
    tiny_wav(&good);
    let (g, missing) = (good.to_str().unwrap(), "/nonexistent/a.wav");
    let o = run(&["info", "--json", g, missing, g]);
    assert_eq!(code(&o), 3, "{}", err(&o));
    let v: serde_json::Value = serde_json::from_str(&out(&o)).unwrap();
    let a = v.as_array().unwrap();
    assert_eq!(a.len(), 3);
    assert_eq!(a[0]["schema"], 1);
    assert_eq!(a[1]["path"], missing);
    assert!(a[1]["error"].is_string());
    assert_eq!(a[2]["sample_rate"], 8000);
}

#[test]
fn broken_default_config_exits_1_but_explicit_exits_2() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("config/lento");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("config.toml"), "this is = = not toml").unwrap();
    let o = run_in(home.path(), &["info", "x.wav"]);
    assert_eq!(code(&o), 1);
    assert!(err(&o).contains("not valid TOML"), "{}", err(&o));
    let bad = dir.join("config.toml");
    let o = run_in(
        home.path(),
        &["--config", bad.to_str().unwrap(), "info", "x.wav"],
    );
    assert_eq!(code(&o), 2);
}

#[test]
fn no_color_after_double_dash_is_not_a_flag() {
    // `--no-color` after `--` is a positional file name, so it is an ordinary missing file.
    let o = run(&["info", "--", "--no-color"]);
    assert_eq!(code(&o), 3);
}

/// A mono 16-bit WAV of `secs` seconds of 440 Hz at 8 kHz.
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

/// Frames in a WAV file by size (mono 16-bit: data bytes / 2).
fn wav_frames(path: &Path) -> usize {
    (std::fs::read(path).unwrap().len() - 44) / 2
}

#[test]
fn render_writes_the_expected_length() {
    let dir = tempfile::tempdir().unwrap();
    let (i, o) = (dir.path().join("in.wav"), dir.path().join("out.wav"));
    sine_wav(&i, 2);
    let r = run(&[
        "render",
        i.to_str().unwrap(),
        "-o",
        o.to_str().unwrap(),
        "-s",
        "50%",
        "--tags",
        "none",
    ]);
    assert_eq!(code(&r), 0, "{}", err(&r));
    assert_eq!(wav_frames(&o), 32000); // round(16000 / 0.5)
    // Refuses to overwrite (5), then -y replaces it.
    let args = [
        "render",
        i.to_str().unwrap(),
        "-o",
        o.to_str().unwrap(),
        "--tags",
        "none",
    ];
    assert_eq!(code(&run(&args)), 5);
    let mut y = args.to_vec();
    y.push("-y");
    assert_eq!(code(&run(&y)), 0);
    assert_eq!(wav_frames(&o), 16000);
    // No partial files are left behind.
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn render_offline_stretch_is_opt_in_with_exact_length() {
    let dir = tempfile::tempdir().unwrap();
    let i = dir.path().join("in.wav");
    sine_wav(&i, 2);
    let dry = |extra: &[&str]| {
        let mut a = vec!["--json", "render", i.to_str().unwrap(), "--dry-run"];
        a.extend_from_slice(extra);
        let o = run(&a);
        assert_eq!(code(&o), 0, "{}", err(&o));
        serde_json::from_str::<serde_json::Value>(&out(&o)).unwrap()["offline_stretch"].clone()
    };
    assert_eq!(dry(&[]), false);
    assert_eq!(dry(&["--offline-stretch"]), true);
    let o = dir.path().join("off.wav");
    let r = run(&[
        "render",
        i.to_str().unwrap(),
        "-o",
        o.to_str().unwrap(),
        "-s",
        "70%",
        "--offline-stretch",
    ]);
    assert_eq!(code(&r), 0, "{}", err(&r));
    assert_eq!(wav_frames(&o), 22857); // round(16000 / 0.7)
}

#[test]
fn render_range_flac_and_directory_output() {
    let dir = tempfile::tempdir().unwrap();
    let i = dir.path().join("in.wav");
    sine_wav(&i, 4);
    let out_dir = dir.path().join("o");
    std::fs::create_dir(&out_dir).unwrap();
    let r = run(&[
        "render",
        i.to_str().unwrap(),
        "-o",
        out_dir.to_str().unwrap(),
        "--range",
        "1-3",
        "-s",
        "50%",
        "-t",
        "flac",
    ]);
    assert_eq!(code(&r), 0, "{}", err(&r));
    let flac = std::fs::read(out_dir.join("in-50.flac")).unwrap();
    // STREAMINFO total samples: 36 bits at byte 21 (low nibble) .. 25.
    let total = (u64::from(flac[21] & 0xF) << 32)
        | u64::from(u32::from_be_bytes([flac[22], flac[23], flac[24], flac[25]]));
    assert_eq!(total, 32000); // 2 s range at 8 kHz, half speed
    let r = run(&[
        "render",
        i.to_str().unwrap(),
        "-o",
        out_dir.join("b.wav").to_str().unwrap(),
        "--from",
        "1",
        "--to",
        "start+3",
        "--tags",
        "none",
    ]);
    assert_eq!(code(&r), 0, "{}", err(&r));
    assert_eq!(wav_frames(&out_dir.join("b.wav")), 16000); // 2 s at 8 kHz
}

#[test]
fn render_to_stdout_is_a_wav_stream() {
    let dir = tempfile::tempdir().unwrap();
    let i = dir.path().join("in.wav");
    sine_wav(&i, 1);
    let r = run(&["render", i.to_str().unwrap(), "-o", "-"]);
    assert_eq!(code(&r), 0, "{}", err(&r));
    let b = r.stdout;
    assert_eq!(&b[..4], b"RIFF");
    assert_eq!(&b[8..12], b"WAVE");
    assert_eq!(&b[4..8], &[0xFF; 4]);
    assert_eq!(&b[36..40], b"data");
    assert_eq!(&b[40..44], &[0xFF; 4]);
    assert_eq!(b.len(), 44 + 8000 * 2);
}

#[test]
fn render_bad_arguments_exit_2() {
    let dir = tempfile::tempdir().unwrap();
    let i = dir.path().join("in.wav");
    sine_wav(&i, 1);
    let (i, o) = (i.to_str().unwrap(), dir.path().join("o.wav"));
    let o = o.to_str().unwrap();
    for extra in [
        &["--range", "garbage"][..],
        &["--range", "0.8-0.2"],
        &["--from", "5"],
        &["--from", "@nope"],
        &["--repeat", "2"],
        &["--bits", "32f", "-t", "flac"],
    ] {
        let mut a = vec!["render", i, "-o", o];
        a.extend(extra);
        let r = run(&a);
        assert_eq!(code(&r), 2, "{extra:?}: {}", err(&r));
    }
    assert!(!Path::new(o).exists());
}

#[test]
fn render_json_progress_events() {
    let dir = tempfile::tempdir().unwrap();
    let (i, o) = (dir.path().join("in.wav"), dir.path().join("o.wav"));
    sine_wav(&i, 2);
    let r = run(&[
        "--json",
        "render",
        i.to_str().unwrap(),
        "-o",
        o.to_str().unwrap(),
    ]);
    assert_eq!(code(&r), 0, "{}", err(&r));
    let lines: Vec<serde_json::Value> = out(&r)
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    let progress = lines.iter().find(|v| v["event"] == "progress").unwrap();
    let mut p = progress.clone();
    p["file"] = "<file>".into();
    p["pct"] = "<pct>".into();
    insta::assert_json_snapshot!("render_progress_line", p);
    let done = lines.last().unwrap();
    assert_eq!(
        (&done["event"], &done["schema"]),
        (&"done".into(), &1.into())
    );
    assert!((done["duration_s"].as_f64().unwrap() - 2.0).abs() < 0.01);
    // With audio on stdout the events go to stderr.
    let r = run(&["--json", "render", i.to_str().unwrap(), "-o", "-"]);
    assert!(err(&r).contains("\"event\":\"done\""), "{}", err(&r));
    // Failures produce an error event.
    let r = run(&[
        "--json",
        "render",
        "/nonexistent.wav",
        "-o",
        o.to_str().unwrap(),
        "-y",
    ]);
    assert_eq!(code(&r), 3);
    assert!(out(&r).contains("\"event\":\"error\"") && out(&r).contains("\"code\":3"));
}

#[cfg(unix)]
#[test]
fn sigint_cancels_with_130_and_leaves_no_files() {
    let dir = tempfile::tempdir().unwrap();
    let (i, o) = (dir.path().join("in.wav"), dir.path().join("out.wav"));
    sine_wav(&i, 1500);
    let mut child = Command::new(env!("CARGO_BIN_EXE_lento"))
        .args([
            "render",
            i.to_str().unwrap(),
            "-o",
            o.to_str().unwrap(),
            "-s",
            "25%",
            "--json",
            "--progress",
            "always",
        ])
        .stdout(std::process::Stdio::piped())
        .env_clear()
        .env("HOME", dir.path())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    // Wait for the first progress event: the handler is installed and the render is
    // running, so the signal neither races the install nor a render that already ended.
    let mut lines = std::io::BufRead::lines(std::io::BufReader::new(child.stdout.take().unwrap()));
    assert!(
        lines.any(|l| l.unwrap().contains("\"progress\"")),
        "no progress event before exit"
    );
    Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .unwrap();
    let status = child.wait().unwrap();
    assert_eq!(status.code(), Some(130));
    let names: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["in.wav"], "{names:?}");
}

fn run_env(env: &[(&str, &str)], args: &[&str]) -> Output {
    let home = tempfile::tempdir().unwrap();
    Command::new(env!("CARGO_BIN_EXE_lento"))
        .args(args)
        .env_clear()
        .env("HOME", home.path())
        .env("XDG_CONFIG_HOME", home.path().join("config"))
        .envs(env.iter().copied())
        .output()
        .unwrap()
}

#[test]
fn spec_cli_001_ac4_no_color_env_and_flag_turn_colour_off() {
    // CLICOLOR_FORCE makes clap colour even though the output is a pipe.
    let esc = |o: &Output| err(o).contains('\x1b') || out(o).contains('\x1b');
    let force = [("CLICOLOR_FORCE", "1")];
    assert!(
        esc(&run_env(&force, &["bogus"])),
        "colour is on by default here"
    );
    assert!(esc(&run_env(&force, &["--help"])));
    // NO_COLOR (non-empty) wins over the force switch, for errors and help.
    let nc = [("CLICOLOR_FORCE", "1"), ("NO_COLOR", "1")];
    assert!(!esc(&run_env(&nc, &["bogus"])));
    assert!(!esc(&run_env(&nc, &["--help"])));
    // So does --no-color.
    assert!(!esc(&run_env(&force, &["--no-color", "bogus"])));
    assert!(!esc(&run_env(&force, &["--no-color", "--help"])));
    // Still a usage error with the same exit code.
    assert_eq!(code(&run_env(&nc, &["bogus"])), 2);
}

#[test]
fn spec_cli_010_ac5_dry_run_prints_settings_and_names_without_rendering() {
    let dir = tempfile::tempdir().unwrap();
    let i = dir.path().join("in.wav");
    sine_wav(&i, 4);
    let out_dir = dir.path().join("o");
    std::fs::create_dir(&out_dir).unwrap();
    let (is, os) = (i.to_str().unwrap(), out_dir.to_str().unwrap());
    let args = [
        "render",
        is,
        "-o",
        os,
        "-s",
        "70%",
        "-p",
        "-2st+15c",
        "--bits",
        "24",
        "--dither",
        "none",
        "--range",
        "1-2",
        "--dry-run",
    ];
    let mut json_args = vec!["--json", "--quality", "fast"];
    json_args.extend(args);
    let o = run(&json_args);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let v: serde_json::Value = serde_json::from_str(&out(&o)).unwrap();
    assert_eq!(v["schema"], 1);
    assert_eq!(v["input"], is);
    assert_eq!(v["output"], out_dir.join("in-70.wav").to_str().unwrap());
    assert!((v["speed_percent"].as_f64().unwrap() - 70.0).abs() < 1e-9);
    assert!((v["pitch_cents"].as_f64().unwrap() + 185.0).abs() < 1e-9);
    assert_eq!(v["quality"], "fast");
    assert_eq!(v["bypass"], false);
    assert_eq!(v["offline_stretch"], false);
    assert_eq!(v["format"], "Wav24");
    assert_eq!(v["dither"], "None");
    assert_eq!(v["range"]["from"], 1.0);
    assert_eq!(v["range"]["to"], 2.0);
    // Human form: every setting is named on stdout.
    let mut text_args = vec!["--quality", "fast"];
    text_args.extend(args);
    let text = out(&run(&text_args));
    for want in [
        "speed:   70.0%",
        "pitch:   -185 cents",
        "quality: fast",
        "stretch: real-time",
        "format:  Wav24",
        "dither:  None",
        "range:   1.000 s to 2.000 s",
        "in-70.wav",
    ] {
        assert!(text.contains(want), "missing {want:?} in:\n{text}");
    }
    // `-o -` is shown as "-", and nothing is rendered or created.
    let o = run(&["--json", "render", is, "-o", "-", "--dry-run"]);
    let v: serde_json::Value = serde_json::from_str(&out(&o)).unwrap();
    assert_eq!(v["output"], "-");
    assert_eq!(std::fs::read_dir(&out_dir).unwrap().count(), 0);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
}

#[test]
fn spec_cli_003_ac1_unwritable_output_exits_5() {
    let dir = tempfile::tempdir().unwrap();
    let i = dir.path().join("in.wav");
    sine_wav(&i, 1);
    let is = i.to_str().unwrap();
    // The parent directory does not exist.
    let bad = dir.path().join("missing").join("o.wav");
    let o = run(&["render", is, "-o", bad.to_str().unwrap()]);
    assert_eq!(code(&o), 5, "{}", err(&o));
    // An existing output without -y is 5 too.
    let ex = dir.path().join("ex.wav");
    std::fs::write(&ex, b"x").unwrap();
    let o = run(&["render", is, "-o", ex.to_str().unwrap()]);
    assert_eq!(code(&o), 5, "{}", err(&o));
    assert_eq!(std::fs::read(&ex).unwrap(), b"x");
    // A read-only directory (running as root ignores modes, so only check if it held).
    use std::os::unix::fs::PermissionsExt;
    let ro = dir.path().join("ro");
    std::fs::create_dir(&ro).unwrap();
    std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o555)).unwrap();
    let o = run(&["render", is, "-o", ro.join("o.wav").to_str().unwrap()]);
    let wrote = ro.join("o.wav").exists();
    std::fs::set_permissions(&ro, std::fs::Permissions::from_mode(0o755)).unwrap();
    if !wrote {
        assert_eq!(code(&o), 5, "{}", err(&o));
    }
}
