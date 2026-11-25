// SPDX-License-Identifier: GPL-3.0-or-later
//! M4-11b: `lento batch` (SPEC-CLI-020, SPEC-EXP-030) and `session export/import/edit`
//! (SPEC-CLI-013). Every test runs on generated WAVs in its own temp dir; none depends on
//! timing except the Ctrl-C test, which waits for the process, not for a clock.

#![allow(clippy::unwrap_used)]
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

const RATE: u32 = 8000;

fn cmd(home: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_lento"));
    c.args(args)
        .env_clear()
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_DATA_HOME", home.join("data"));
    c
}

fn run_in(home: &Path, args: &[&str]) -> Output {
    cmd(home, args).output().unwrap()
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap()
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

/// A mono 16-bit WAV: a sine of `freq` Hz, `secs` seconds long.
fn wav(path: &Path, secs: u32, freq: f32) {
    let data: Vec<u8> = (0..RATE * secs)
        .flat_map(|i| {
            let x = (i as f32 * freq * std::f32::consts::TAU / RATE as f32).sin();
            ((x * 8000.0) as i16).to_le_bytes()
        })
        .collect();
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

struct Dir(tempfile::TempDir);

impl Dir {
    fn new() -> Self {
        let d = Dir(tempfile::tempdir().unwrap());
        std::fs::create_dir(d.p("in")).unwrap();
        d
    }
    fn p(&self, name: &str) -> PathBuf {
        self.0.path().join(name)
    }
    fn s(&self, name: &str) -> String {
        self.p(name).to_str().unwrap().to_owned()
    }
    /// `n` good inputs `in/t1.wav`..; returns their paths as strings.
    fn inputs(&self, n: u32) -> Vec<String> {
        (1..=n)
            .map(|i| {
                wav(
                    &self.p(&format!("in/t{i}.wav")),
                    1,
                    200.0 + 100.0 * i as f32,
                );
                self.s(&format!("in/t{i}.wav"))
            })
            .collect()
    }
    fn names(&self, dir: &str) -> Vec<String> {
        let mut v: Vec<_> = std::fs::read_dir(self.p(dir))
            .map(|r| {
                r.map(|e| e.unwrap().file_name().into_string().unwrap())
                    .collect()
            })
            .unwrap_or_default();
        v.sort();
        v
    }
}

fn batch(d: &Dir, inputs: &[String], out_dir: &str, extra: &[&str]) -> Output {
    let od = d.s(out_dir);
    let mut a = vec!["batch"];
    a.extend(inputs.iter().map(String::as_str));
    a.extend(["--out-dir", &od, "--tags", "none"]);
    a.extend(extra);
    run_in(d.0.path(), &a)
}

#[test]
fn one_corrupt_file_of_six_gives_five_outputs_exit_8_and_a_named_summary() {
    let d = Dir::new();
    let mut inputs = d.inputs(5);
    std::fs::write(d.p("in/bad.wav"), b"this is not audio at all").unwrap();
    inputs.insert(2, d.s("in/bad.wav"));
    let o = batch(&d, &inputs, "out", &["-s", "50%", "-j", "3", "--json"]);
    assert_eq!(code(&o), 8, "{}", err(&o));
    assert_eq!(d.names("out").len(), 5, "{:?}", d.names("out"));
    assert!(err(&o).contains("bad.wav"), "{}", err(&o));
    let v: serde_json::Value = serde_json::from_str(&out(&o)).unwrap();
    assert_eq!(
        (v["total"].as_u64(), v["ok"].as_u64(), v["failed"].as_u64()),
        (Some(6), Some(5), Some(1))
    );
    let f = &v["files"][2];
    assert_eq!(f["status"], "failed");
    assert!(f["input"].as_str().unwrap().ends_with("bad.wav"));
    assert_eq!(f["code"], 4);
    assert_eq!(v["files"][0]["status"], "ok");
}

#[test]
fn one_job_and_four_jobs_give_identical_files() {
    let d = Dir::new();
    let inputs = d.inputs(6);
    for (dir, j) in [("o1", "1"), ("o4", "4")] {
        let o = batch(&d, &inputs, dir, &["-s", "75%", "-p", "-2", "-j", j]);
        assert_eq!(code(&o), 0, "{}", err(&o));
    }
    let names = d.names("o1");
    assert_eq!(names.len(), 6);
    assert_eq!(names, d.names("o4"));
    for n in names {
        let (a, b) = (
            std::fs::read(d.p("o1").join(&n)).unwrap(),
            std::fs::read(d.p("o4").join(&n)).unwrap(),
        );
        assert!(a == b, "{n} differs between -j 1 and -j 4");
    }
}

#[test]
fn existing_outputs_are_kept_without_y_and_replaced_with_it() {
    let d = Dir::new();
    let inputs = d.inputs(2);
    assert_eq!(code(&batch(&d, &inputs, "out", &["-s", "50%"])), 0);
    let before = std::fs::read(d.p("out/t1-50.wav")).unwrap();
    let o = batch(&d, &inputs, "out", &["-s", "50%"]);
    assert_eq!(code(&o), 8, "{}", err(&o));
    assert!(err(&o).contains("exists"), "{}", err(&o));
    assert_eq!(before, std::fs::read(d.p("out/t1-50.wav")).unwrap());
    assert_eq!(code(&batch(&d, &inputs, "out", &["-s", "50%", "-y"])), 0);
}

/// An existing output is one file's failure (exit 8 overall); the other files still render.
#[test]
fn an_existing_output_fails_only_its_own_file() {
    let d = Dir::new();
    let inputs = d.inputs(3);
    std::fs::create_dir(d.p("out")).unwrap();
    std::fs::write(d.p("out/t2-50.wav"), b"keep me").unwrap();
    let o = batch(&d, &inputs, "out", &["-s", "50%", "-j", "1"]);
    assert_eq!(code(&o), 8, "{}", err(&o));
    assert_eq!(d.names("out"), ["t1-50.wav", "t2-50.wav", "t3-50.wav"]);
    assert_eq!(std::fs::read(d.p("out/t2-50.wav")).unwrap(), b"keep me");
}

#[test]
fn an_output_equal_to_its_input_is_refused_and_the_input_survives() {
    let d = Dir::new();
    let inputs = d.inputs(1);
    let before = std::fs::read(&inputs[0]).unwrap();
    let o = batch(
        &d,
        &inputs,
        "in",
        &["--name-template", "{stem}.{ext}", "-y"],
    );
    assert_eq!(code(&o), 8, "{}", err(&o));
    assert_eq!(before, std::fs::read(&inputs[0]).unwrap());
    assert_eq!(d.names("in"), ["t1.wav"]);
}

#[test]
fn quoted_globs_and_several_speeds_expand_to_one_output_each() {
    let d = Dir::new();
    d.inputs(3);
    std::fs::write(d.p("in/notes.txt"), "x").unwrap();
    let pat = d.s("in/t?.wav");
    let o = batch(&d, &[pat], "out", &["--speed", "50,100"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    assert_eq!(
        d.names("out"),
        [
            "t1-100.wav",
            "t1-50.wav",
            "t2-100.wav",
            "t2-50.wav",
            "t3-100.wav",
            "t3-50.wav"
        ]
    );
    let none = d.s("in/*.flac");
    assert_eq!(code(&batch(&d, &[none], "out2", &[])), 2);
}

#[test]
fn same_stems_need_a_template_with_n() {
    let d = Dir::new();
    let a = d.inputs(1);
    std::fs::create_dir(d.p("in2")).unwrap();
    wav(&d.p("in2/t1.wav"), 1, 300.0);
    let both = [a[0].clone(), d.s("in2/t1.wav")];
    assert_eq!(code(&batch(&d, &both, "out", &[])), 2);
    let o = batch(&d, &both, "out", &["--name-template", "{stem}-{n}.{ext}"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    assert_eq!(d.names("out"), ["t1-1.wav", "t1-2.wav"]);
}

/// SPEC-EXP-030 AC4: loops by name come from each file's own session. `solo` exists in the
/// first file's session only, so the second file fails and the first is rendered.
#[test]
fn each_file_uses_its_own_session_for_named_loops() {
    let d = Dir::new();
    let inputs = d.inputs(2);
    let pack = d.p("pack.json");
    std::fs::write(
        &pack,
        r#"{"format":"lento-loops","version":1,
            "loops":[{"name":"solo","a":0.25,"b":0.75}],"markers":[]}"#,
    )
    .unwrap();
    let o = run_in(
        d.0.path(),
        &["session", "import", &inputs[0], pack.to_str().unwrap()],
    );
    assert_eq!(code(&o), 0, "{}", err(&o));
    let o = batch(&d, &inputs, "out", &["--loop", "@solo", "--repeat", "2"]);
    assert_eq!(code(&o), 8, "{}", err(&o));
    assert!(
        err(&o).contains("solo") && err(&o).contains("t2.wav"),
        "{}",
        err(&o)
    );
    assert_eq!(d.names("out").len(), 1);
    // 2 passes of 0.5 s.
    let n = (std::fs::metadata(d.p("out").join(&d.names("out")[0]))
        .unwrap()
        .len()
        - 44)
        / 2;
    assert!(n.abs_diff(RATE.into()) < 400, "{n}");
}

#[test]
fn batch_usage_errors_exit_2() {
    let d = Dir::new();
    let inputs = d.inputs(1);
    let od = d.s("out");
    let i = &inputs[0];
    for extra in [
        &["--session", "abcd"][..],
        &["-j", "0"][..],
        &["--speed", "fast"][..],
        &["-t", "ogg", "--bits", "24"][..],
    ] {
        let mut a = vec!["batch", i, "--out-dir", &od];
        a.extend(extra);
        assert_eq!(code(&run_in(d.0.path(), &a)), 2, "{extra:?}");
    }
    assert_eq!(
        code(&run_in(d.0.path(), &["batch", i])),
        2,
        "needs --out-dir"
    );
}

/// SPEC-CLI-020 / EXP-030: Ctrl-C stops the batch within about a second, leaves no partial
/// file and exits 130.
#[cfg(unix)]
#[test]
fn ctrl_c_cancels_the_batch_and_leaves_no_partial_files() {
    let d = Dir::new();
    let inputs: Vec<String> = (1..=6)
        .map(|i| {
            wav(&d.p(&format!("in/long{i}.wav")), 600, 300.0);
            d.s(&format!("in/long{i}.wav"))
        })
        .collect();
    let od = d.s("out");
    let mut a = vec!["batch"];
    a.extend(inputs.iter().map(String::as_str));
    a.extend(["--out-dir", &od, "-s", "60%", "-j", "2", "--tags", "none"]);
    let mut child = cmd(d.0.path(), &a).stderr(Stdio::piped()).spawn().unwrap();
    // "[0/6] starting" is printed once the Ctrl-C handler is installed.
    let mut stderr = std::io::BufReader::new(child.stderr.take().unwrap());
    let mut first = String::new();
    std::io::BufRead::read_line(&mut stderr, &mut first).unwrap();
    assert!(first.starts_with("[0/6] starting"), "{first:?}");
    assert!(child.try_wait().unwrap().is_none(), "the batch ended early");
    let sent = Instant::now();
    let kill = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .unwrap();
    assert!(kill.success());
    let status = child.wait().unwrap();
    assert!(
        sent.elapsed() < Duration::from_secs(2),
        "took {:?}",
        sent.elapsed()
    );
    assert_eq!(status.code(), Some(130));
    assert_eq!(d.names("out"), Vec::<String>::new());
}

#[test]
fn session_export_import_round_trips_loops_and_markers() {
    let d = Dir::new();
    let inputs = d.inputs(2);
    let pack = d.p("pack.json");
    std::fs::write(
        &pack,
        r#"{"format":"lento-loops","version":1,
            "loops":[{"name":"intro","a":0.1,"b":0.4}],
            "markers":[{"t":0.5,"label":"verse"}]}"#,
    )
    .unwrap();
    let o = run_in(
        d.0.path(),
        &["session", "import", &inputs[0], pack.to_str().unwrap()],
    );
    assert_eq!(code(&o), 0, "{}", err(&o));
    assert!(
        err(&o).contains("1 loop") && err(&o).contains("1 marker"),
        "{}",
        err(&o)
    );
    let o = run_in(d.0.path(), &["session", "export", &inputs[0]]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let exported = out(&o);
    assert!(
        exported.contains("intro") && exported.contains("verse"),
        "{exported}"
    );
    // Importing the export into the other file gives it the same loop and marker.
    std::fs::write(&pack, &exported).unwrap();
    let o = run_in(
        d.0.path(),
        &["session", "import", &inputs[1], pack.to_str().unwrap()],
    );
    assert_eq!(code(&o), 0, "{}", err(&o));
    let o = run_in(d.0.path(), &["--json", "session", "show", &inputs[1]]);
    let v: serde_json::Value = serde_json::from_str(&out(&o)).unwrap();
    assert_eq!(v["loops"][0]["name"], "intro");
    assert_eq!(v["markers"][0]["label"], "verse");
    // A wrong file is refused and changes nothing.
    std::fs::write(&pack, r#"{"format":"other","version":1}"#).unwrap();
    let o = run_in(
        d.0.path(),
        &["session", "import", &inputs[1], pack.to_str().unwrap()],
    );
    assert_ne!(code(&o), 0);
    let o = run_in(d.0.path(), &["--json", "session", "show", &inputs[1]]);
    let v: serde_json::Value = serde_json::from_str(&out(&o)).unwrap();
    assert_eq!(v["loops"].as_array().unwrap().len(), 1);
}

#[cfg(unix)]
#[test]
fn session_edit_runs_the_editor_and_saves_valid_json_only() {
    let d = Dir::new();
    let inputs = d.inputs(1);
    let editor = |script: &str| {
        let mut c = cmd(d.0.path(), &["session", "edit", &inputs[0]]);
        c.env("EDITOR", script)
            .env("PATH", std::env::var("PATH").unwrap());
        c.output().unwrap()
    };
    let speed = |d: &Dir| {
        let o = run_in(d.0.path(), &["--json", "session", "show", &inputs[0]]);
        serde_json::from_str::<serde_json::Value>(&out(&o)).unwrap()["playback"]["speed_percent"]
            .as_f64()
    };
    let o = editor(r#"sed -i 's/"speed": 1.0/"speed": 0.5/'"#);
    assert_eq!(code(&o), 0, "{}", err(&o));
    assert_eq!(speed(&d), Some(50.0));
    // Broken JSON: the session stays as it was.
    let o = editor("sh -c 'echo {nope > \"$0\"'");
    assert_ne!(code(&o), 0);
    assert_eq!(speed(&d), Some(50.0));
    // No editor at all.
    let o = run_in(d.0.path(), &["session", "edit", &inputs[0]]);
    assert_ne!(code(&o), 0);
    assert!(err(&o).contains("EDITOR"), "{}", err(&o));
}
