// SPDX-License-Identifier: GPL-3.0-or-later
//! M5-08b: `lento stems split|list` and `render --stems` on the fake backend (any stem count).

#![allow(clippy::unwrap_used)]
use std::path::Path;
use std::process::{Command, Output};
use std::time::Duration;

const RATE: u32 = 8000;

fn run_in(home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_lento"))
        .args(args)
        .env_clear()
        .env("HOME", home)
        .env("XDG_CONFIG_HOME", home.join("config"))
        .env("XDG_DATA_HOME", home.join("data"))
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

#[test]
fn split_json_prints_file_backend_and_stems() {
    let f = Fx::new();
    let o = f.run(&["--json", "stems", "split", &f.song, "--backend", "fake:3"]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    let j: serde_json::Value = serde_json::from_str(out(&o).trim()).unwrap();
    assert_eq!(j["file"], f.song.as_str());
    assert_eq!(j["backend"], "fake-3");
    assert_eq!(j["stems"].as_array().unwrap().len(), 3, "{j}");
}

#[test]
fn a_cached_split_is_not_repeated_unless_forced() {
    let f = Fx::new();
    let first = f.split("fake:3");
    assert!(!err(&first).contains("already cached"), "{}", err(&first));
    let second = f.split("fake:3");
    assert_eq!(second.status.code(), Some(0));
    assert!(err(&second).contains("already cached"), "{}", err(&second));
    assert_eq!(out(&second), out(&first));
    let forced = f.run(&["stems", "split", &f.song, "--backend", "fake:3", "--force"]);
    assert_eq!(forced.status.code(), Some(0), "{}", err(&forced));
    assert!(!err(&forced).contains("already cached"), "{}", err(&forced));
}

#[test]
fn split_exit_codes_are_1_for_a_failed_split_and_2_for_usage() {
    let f = Fx::new();
    // The built-in model is not downloaded: a failed split, exit 1, with the message.
    let o = f.run(&["stems", "split", &f.song]);
    assert_eq!(o.status.code(), Some(1), "{}", err(&o));
    assert!(err(&o).contains("not downloaded"), "{}", err(&o));
    let o = f.split("nonsense");
    assert_eq!(o.status.code(), Some(2), "{}", err(&o));
    let o = f.run(&[
        "stems",
        "split",
        "/nonexistent/song.wav",
        "--backend",
        "fake:3",
    ]);
    assert_eq!(o.status.code(), Some(2), "{}", err(&o));
}

#[test]
fn split_progress_goes_to_stderr_only_when_asked_for() {
    // 2 chunks of 4096 frames, 300 ms each: a few polls of the progress loop.
    let run = |extra: &[&str]| {
        let f = Fx::new();
        let mut a = vec!["stems", "split", &f.song, "--backend", "fake-slow:3:300"];
        a.extend(extra);
        let o = f.run(&a);
        assert_eq!(o.status.code(), Some(0), "{}", err(&o));
        (out(&o), err(&o))
    };
    let (so, se) = run(&["--progress", "always"]);
    assert!(se.contains("splitting"), "{se}");
    assert!(!so.contains("splitting"), "{so}");
    assert!(!run(&["--progress", "always", "-q"]).1.contains("splitting"));
    assert!(
        !run(&["--progress", "always", "--json"])
            .1
            .contains("splitting")
    );
}

#[cfg(unix)]
#[test]
fn sigint_mid_split_exits_130_and_leaves_no_cache_entry() {
    use std::io::Read;
    use std::process::Stdio;
    let f = Fx::new();
    // 2 chunks of 4096 frames at 2 s each: the split takes 4 s unless it is cancelled.
    let mut child = Command::new(env!("CARGO_BIN_EXE_lento"))
        .args([
            "stems",
            "split",
            &f.song,
            "--backend",
            "fake-slow:3:2000",
            "--progress",
            "always",
        ])
        .env_clear()
        .env("HOME", f.dir.path())
        .env("XDG_CONFIG_HOME", f.dir.path().join("config"))
        .env("XDG_CACHE_HOME", f.dir.path().join("cache"))
        .env("XDG_DATA_HOME", f.dir.path().join("data"))
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The first progress text means the handler is installed and the split is running.
    let mut e = child.stderr.take().unwrap();
    let mut seen = Vec::new();
    let mut b = [0u8; 1];
    while !String::from_utf8_lossy(&seen).contains("splitting") {
        assert_eq!(e.read(&mut b).unwrap(), 1, "no progress before exit");
        seen.push(b[0]);
    }
    let t = std::time::Instant::now();
    Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .unwrap();
    let status = child.wait().unwrap();
    assert_eq!(status.code(), Some(130));
    assert!(
        t.elapsed() < Duration::from_millis(3000),
        "{:?}",
        t.elapsed()
    );
    let l = f.run(&["stems", "list", &f.song, "--backend", "fake:3"]);
    assert_eq!(out(&l).trim(), "none", "{}", out(&l));
    // No half-written cache folder either: nothing but (at most) empty folders is left.
    fn files(d: &Path) -> usize {
        std::fs::read_dir(d).map_or(0, |r| {
            r.flatten()
                .map(|e| {
                    if e.path().is_dir() {
                        files(&e.path())
                    } else {
                        1
                    }
                })
                .sum()
        })
    }
    assert_eq!(files(&f.dir.path().join("cache")), 0);
}

#[test]
fn stems_download_of_a_present_model_does_not_download_and_exits_0() {
    let f = Fx::new();
    // The manifest's htdemucs entry: a sparse file of its size, with the sidecar that
    // `ModelStore` writes after verifying the hash (keyed by size and mtime), so no 300 MB
    // file is hashed and nothing is fetched.
    let (size, sha) = (
        304_321_552u64,
        "d2b401f322558cd57d67a752ed7be3fa55178a0626011eda8ac7bb74e17280c0",
    );
    let dir = f.dir.path().join("data/lento/models");
    std::fs::create_dir_all(&dir).unwrap();
    let h = std::fs::File::create(dir.join("htdemucs.onnx")).unwrap();
    h.set_len(size).unwrap();
    let mtime = h
        .metadata()
        .unwrap()
        .modified()
        .unwrap()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::fs::write(
        dir.join("htdemucs.onnx.sha256ok"),
        format!("{sha} {size} {mtime}"),
    )
    .unwrap();
    let o = f.run(&["stems", "download"]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    assert!(err(&o).contains("already downloaded"), "{}", err(&o));
    assert!(!err(&o).contains("downloading"), "{}", err(&o));
    assert!(out(&o).trim().ends_with("htdemucs.onnx"), "{}", out(&o));
}

#[test]
fn render_stems_starts_from_the_sessions_saved_mix() {
    use lento_session::{Session, Store};
    let f = Fx::new();
    let names = out(&f.split("fake:3"));
    let first = names.lines().next().unwrap().to_string();
    let other = names.lines().nth(1).unwrap().to_string();
    let mut s = Session::default();
    s.stems.set_mute(&first, true);
    let song = Path::new(&f.song);
    Store::new(f.dir.path().join("sessions"))
        .save_for(song, &lento_session::fast_id(song).unwrap(), &s)
        .unwrap();
    let go = |name: &str, spec: &str| {
        let o = f.out(name);
        let r = f.run(&[
            "render",
            &f.song,
            "-o",
            o.to_str().unwrap(),
            "--tags",
            "none",
            "--stems",
            spec,
            "--stems-backend",
            "fake:3",
        ]);
        assert_eq!(r.status.code(), Some(0), "{}", err(&r));
        rms(&o)
    };
    let o = f.render("all.wav", &format!("{first}=0dB"), "fake:3");
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    let all = rms(&f.out("all.wav"));
    let share = |x: f64| (x / all).powi(2);
    // The saved mute stays when the flag names another stem; the flag overrides it per stem.
    let kept = go("kept.wav", &format!("{other}=0dB"));
    assert!((share(kept) - 2.0 / 3.0).abs() < 0.06, "{}", share(kept));
    let undone = go("undone.wav", &format!("{first}=0dB"));
    assert!((share(undone) - 1.0).abs() < 0.06, "{}", share(undone));
}

#[test]
fn list_shows_stems_cached_under_an_unknown_model_dir() {
    fn copy(a: &Path, b: &Path) {
        std::fs::create_dir_all(b).unwrap();
        for e in std::fs::read_dir(a).unwrap().flatten() {
            std::fs::copy(e.path(), b.join(e.file_name())).unwrap();
        }
    }
    let f = Fx::new();
    assert_eq!(f.split("fake:3").status.code(), Some(0));
    let root = f.dir.path().join("cache/lento/stems");
    let id_dir = std::fs::read_dir(&root)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    copy(&id_dir.join("fake-3"), &id_dir.join("my-custom-model"));
    let l = f.run(&["stems", "list", &f.song]);
    assert!(out(&l).contains("fake-3: "), "{}", out(&l));
    assert!(out(&l).contains("my-custom-model: "), "{}", out(&l));
    let j = f.run(&["--json", "stems", "list", &f.song]);
    assert!(out(&j).contains("my-custom-model"), "{}", out(&j));
}

/// M7-03 AC4: `render --stems` takes nested names from a cached second pass (here a copy of the
/// parent split stored as the re-split of `stem1`), and the nested mix rule applies: the parent
/// is not summed while its children are loaded, and its mute and solo carry to them.
#[test]
fn render_stems_accepts_nested_names_from_a_cached_second_pass() {
    let f = Fx::new();
    assert_eq!(f.split("fake:2").status.code(), Some(0));
    let root = f.dir.path().join("cache/lento/stems");
    let id_dir = std::fs::read_dir(&root)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let kids = id_dir.join("fake-2/stem1/m");
    std::fs::create_dir_all(&kids).unwrap();
    for e in std::fs::read_dir(id_dir.join("fake-2")).unwrap().flatten() {
        if e.path().is_file() {
            std::fs::copy(e.path(), kids.join(e.file_name())).unwrap();
        }
    }
    let ok = |name: &str, spec: &str| {
        let o = f.render(name, spec, "fake:2");
        assert_eq!(o.status.code(), Some(0), "{}", err(&o));
        rms(&f.out(name))
    };
    // Loaded: stem1/stem1 (even frames), stem1/stem2 (odd), stem2 (odd); stem1 is not summed.
    // Energies (song = 1): even 0.5, odd frames twice the amplitude 2.0, so all = 2.5.
    let all = ok("all.wav", "stem2=0dB");
    let share = |x: f64| (x / all).powi(2);
    let child = ok("child.wav", "stem1/stem1=solo");
    let parent = ok("parent.wav", "STEM1=solo");
    let off = ok("off.wav", "stem1=off,stem2=off");
    assert!(
        (share(child) - 0.2).abs() < 0.05 && (share(parent) - 0.4).abs() < 0.05,
        "shares: child {:.3} parent {:.3}",
        share(child),
        share(parent)
    );
    assert!(
        off < 1e-3,
        "muted parent leaves its children playing: {off}"
    );
    let o = f.render("bad.wav", "stem1/nope=off", "fake:2");
    assert_eq!(o.status.code(), Some(2), "{}", err(&o));
    assert!(err(&o).contains("stem1/stem2"), "{}", err(&o));
}

/// M7-04 AC6: `stems split --stem` runs the lead/backing second pass on a cached stem with the
/// user's `audio-separator` (a fake script here) and lists `<stem>/lead` and `<stem>/backing`.
#[cfg(unix)]
#[test]
fn stem_option_runs_the_lead_backing_second_pass() {
    use std::os::unix::fs::PermissionsExt;
    let f = Fx::new();
    assert_eq!(f.split("fake:2").status.code(), Some(0));
    let bin = f.dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let tool = bin.join("audio-separator");
    std::fs::write(
        &tool,
        r#"#!/bin/sh
in="$1"; out=; for a in "$@"; do if [ "$p" = --output_dir ]; then out="$a"; fi; p="$a"; done
cp "$in" "$out/song_(Instrumental)_m.wav"; cp "$in" "$out/song_(Vocals)_m.wav"
"#,
    )
    .unwrap();
    std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
    let run = |extra: &[&str]| {
        let mut args = vec![
            "stems",
            "split",
            f.song.as_str(),
            "--stem",
            "stem1",
            "--backend",
            "fake:2",
        ];
        args.extend(extra);
        Command::new(env!("CARGO_BIN_EXE_lento"))
            .args(args)
            .env_clear()
            .env(
                "PATH",
                std::env::join_paths(
                    std::iter::once(bin.clone())
                        .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
                )
                .unwrap(),
            )
            .env("HOME", f.dir.path())
            .env("XDG_CONFIG_HOME", f.dir.path().join("config"))
            .env("XDG_DATA_HOME", f.dir.path().join("data"))
            .env("XDG_CACHE_HOME", f.dir.path().join("cache"))
            .env("LENTO_SESSION_DIR", f.dir.path().join("sessions"))
            .output()
            .unwrap()
    };
    let o = run(&["--model", "UVR_MDXNET_KARA_2.onnx"]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    let names: Vec<_> = out(&o).lines().map(str::to_owned).collect();
    assert_eq!(names, ["stem1", "stem1/backing", "stem1/lead", "stem2"]);
    // Second run: cached, no tool needed.
    std::fs::remove_file(&tool).unwrap();
    let o = run(&["--model", "UVR_MDXNET_KARA_2.onnx"]);
    assert_eq!(o.status.code(), Some(0), "{}", err(&o));
    assert!(err(&o).contains("already cached"), "{}", err(&o));
    // Without cached stems: a readable error.
    let g = Fx::new();
    let o = g.run(&[
        "stems",
        "split",
        &g.song,
        "--stem",
        "vocals",
        "--backend",
        "fake:2",
    ]);
    assert_ne!(o.status.code(), Some(0));
    assert!(err(&o).contains("no cached stems"), "{}", err(&o));
}
