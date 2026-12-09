// SPDX-License-Identifier: GPL-3.0-or-later
//! M5-08b: `lento stems split|list` and `render --stems` on the fake backend (any stem count).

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
        .env("XDG_DATA_HOME", home.join("data"))
        .env("XDG_CACHE_HOME", home.join("cache"))
        .output()
        .unwrap()
}

fn out(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// A mono 16-bit sine WAV of one second.
fn wav(path: &Path) {
    let data: Vec<u8> = (0..RATE)
        .flat_map(|i| {
            let x = (i as f32 * 440.0 * std::f32::consts::TAU / RATE as f32).sin();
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

/// RMS of the samples after the 44-byte header.
fn rms(path: &Path) -> f64 {
    let b = std::fs::read(path).unwrap();
    let s: Vec<f64> = b[44..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| f64::from(i16::from_le_bytes(*c)) / 32768.0)
        .collect();
    (s.iter().map(|v| v * v).sum::<f64>() / s.len() as f64).sqrt()
}

struct Fx {
    dir: tempfile::TempDir,
    song: String,
}

impl Fx {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let song = dir.path().join("song.wav");
        wav(&song);
        Fx {
            song: song.to_str().unwrap().into(),
            dir,
        }
    }
    fn run(&self, args: &[&str]) -> Output {
        run_in(self.dir.path(), args)
    }
    fn split(&self, backend: &str) -> Output {
        self.run(&["stems", "split", &self.song, "--backend", backend])
    }
    fn render(&self, name: &str, stems: &str, backend: &str) -> Output {
        let o = self.out(name);
        self.run(&[
            "render",
            &self.song,
            "-o",
            o.to_str().unwrap(),
            "--tags",
            "none",
            "--no-session",
            "--stems",
            stems,
            "--stems-backend",
            backend,
        ])
    }
    fn out(&self, name: &str) -> std::path::PathBuf {
        self.dir.path().join(name)
    }
}

#[test]
fn split_prints_the_stem_names_for_any_count_and_list_shows_them() {
    for n in [3, 5] {
        let f = Fx::new();
        let o = f.split(&format!("fake:{n}"));
        assert_eq!(o.status.code(), Some(0), "{}", err(&o));
        assert_eq!(out(&o).lines().count(), n, "{}", out(&o));
        let l = f.run(&["stems", "list", &f.song, "--backend", &format!("fake:{n}")]);
        assert!(out(&l).contains(&format!("fake-{n}:")), "{}", out(&l));
    }
}

#[test]
fn list_without_stems_says_none() {
    let f = Fx::new();
    assert_eq!(out(&f.run(&["stems", "list", &f.song])).trim(), "none");
}

#[test]
fn builtin_split_without_the_model_says_how_to_download_it() {
    let f = Fx::new();
    let o = f.run(&["stems", "split", &f.song]);
    assert_ne!(o.status.code(), Some(0));
    let e = err(&o);
    assert!(
        e.contains("htdemucs") && e.contains("not downloaded"),
        "{e}"
    );
    assert!(
        e.contains("MB") && e.contains("lento stems download htdemucs"),
        "{e}"
    );
}

#[test]
fn stems_models_lists_models_with_size_licence_and_state() {
    let f = Fx::new();
    let o = f.run(&["stems", "models"]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    let t = out(&o);
    let line = t.lines().find(|l| l.starts_with("htdemucs\t")).unwrap();
    assert!(
        line.contains(" MB") && line.ends_with("not downloaded"),
        "{t}"
    );
    assert!(t.lines().count() >= 2, "{t}");
    let j = f.run(&["--json", "stems", "models"]);
    assert!(out(&j).contains("\"downloaded\":false"), "{}", out(&j));
}

#[test]
fn stems_download_of_an_unknown_model_is_a_usage_error() {
    let f = Fx::new();
    let o = f.run(&["stems", "download", "nope"]);
    assert_eq!(o.status.code(), Some(2), "{}", err(&o));
    assert!(err(&o).contains("unknown stem model 'nope'"), "{}", err(&o));
}

#[test]
fn render_stems_mutes_and_attenuates_by_name_case_insensitively() {
    let f = Fx::new();
    let names = out(&f.split("fake:3"));
    let first = names.lines().next().unwrap().to_string();
    let ok = |name: &str, spec: String| {
        let o = f.render(name, &spec, "fake:3");
        assert_eq!(o.status.code(), Some(0), "{}", err(&o));
        rms(&f.out(name))
    };
    let all = ok("all.wav", format!("{first}=0dB"));
    let mute = ok("mute.wav", format!("{}=off", first.to_uppercase()));
    let solo = ok("solo.wav", format!("{first}=solo"));
    let quiet = ok("quiet.wav", format!("{first}=-6dB"));
    // The fake splits frames round-robin, so the 3 stems are disjoint and their energies
    // add: one stem is 1/3 of the energy, muting it leaves 2/3, -6 dB (x0.25) leaves 3/4.
    let share = |x: f64| (x / all).powi(2);
    let near = |x: f64, want: f64| (share(x) - want).abs() < 0.06;
    assert!(
        near(mute, 2.0 / 3.0) && near(solo, 1.0 / 3.0) && near(quiet, 0.75),
        "energy shares: mute {:.3} solo {:.3} -6dB {:.3}",
        share(mute),
        share(solo),
        share(quiet)
    );
    assert!(((mute / all).powi(2) + (solo / all).powi(2) - 1.0).abs() < 0.06);
}

#[test]
fn render_stems_works_with_five_stems() {
    let f = Fx::new();
    let names = out(&f.split("fake:5"));
    let last = names.lines().last().unwrap();
    let o = f.render("x.wav", &format!("{last}=off"), "fake:5");
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
}

#[test]
fn render_stems_errors_are_clear() {
    let f = Fx::new();
    let o = f.render("a.wav", "bass=off", "fake:3");
    assert_eq!(o.status.code(), Some(2));
    assert!(err(&o).contains("lento stems split"), "{}", err(&o));
    f.split("fake:3");
    let o = f.render("b.wav", "kazoo=off", "fake:3");
    assert_eq!(o.status.code(), Some(2));
    let e = err(&o);
    assert!(
        e.contains("unknown stem 'kazoo'") && e.contains("the stems are"),
        "{e}"
    );
    let o = f.render("c.wav", "bass=loud", "fake:3");
    assert_eq!(o.status.code(), Some(2));
}

#[test]
fn fake_backend_is_hidden_from_help() {
    let f = Fx::new();
    let o = f.run(&["stems", "split", "--help"]);
    assert!(!out(&o).contains("fake"));
}
