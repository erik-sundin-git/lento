// SPDX-License-Identifier: GPL-3.0-or-later
//! M4-11a: the `[v1]` render flags of SPEC-CLI-004/010 end to end on generated files:
//! formats and bitrates, EQ, channel, balance, gain, fades, normalisation, loop repeats,
//! trainer, split by markers and several speeds.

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
        .output()
        .unwrap()
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap()
}

fn err(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

/// A 16-bit WAV with a `freq` sine of `secs` seconds in the left channel and `right` in the
/// right one (`None`: a mono file).
fn wav(path: &Path, secs: u32, freq: f32, right: Option<f32>) {
    let channels: u16 = if right.is_some() { 2 } else { 1 };
    let tone = |i: u32, f: f32| {
        let x = (i as f32 * f * std::f32::consts::TAU / RATE as f32).sin();
        ((x * 8000.0) as i16).to_le_bytes()
    };
    let data: Vec<u8> = (0..RATE * secs)
        .flat_map(|i| {
            let l = tone(i, freq);
            let r = right.map(|f| tone(i, f));
            l.into_iter().chain(r.into_iter().flatten())
        })
        .collect();
    let mut w = Vec::new();
    w.extend(b"RIFF");
    w.extend((36 + data.len() as u32).to_le_bytes());
    w.extend(b"WAVEfmt ");
    w.extend(16u32.to_le_bytes());
    w.extend([1, 0]);
    w.extend(channels.to_le_bytes());
    w.extend(RATE.to_le_bytes());
    w.extend((RATE * 2 * u32::from(channels)).to_le_bytes());
    w.extend((2 * channels).to_le_bytes());
    w.extend([16, 0]);
    w.extend(b"data");
    w.extend((data.len() as u32).to_le_bytes());
    w.extend(data);
    std::fs::write(path, w).unwrap();
}

/// Interleaved samples of a 16-bit WAV (first `data` chunk) and its channel count.
fn read(path: &Path) -> (Vec<i16>, usize) {
    let b = std::fs::read(path).unwrap();
    let channels = usize::from(u16::from_le_bytes([b[22], b[23]]));
    let mut at = 12;
    while &b[at..at + 4] != b"data" {
        let n = u32::from_le_bytes(b[at + 4..at + 8].try_into().unwrap()) as usize;
        at += 8 + n + (n & 1);
    }
    let n = u32::from_le_bytes(b[at + 4..at + 8].try_into().unwrap()) as usize;
    let s = b[at + 8..at + 8 + n]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| i16::from_le_bytes(*c))
        .collect();
    (s, channels)
}

fn rms_db(x: impl Iterator<Item = i16>) -> f64 {
    let (sum, n) = x.fold((0.0, 0usize), |(s, n), v| {
        (s + (f64::from(v) / 32768.0).powi(2), n + 1)
    });
    10.0 * (sum / n.max(1) as f64).max(1e-12).log10()
}

/// RMS in dBFS of one channel over the middle of the file (clear of the 5 ms edges).
fn channel_db(path: &Path, ch: usize) -> f64 {
    let (s, n) = read(path);
    let frames = s.len() / n;
    rms_db((frames / 4..frames * 3 / 4).map(|f| s[f * n + ch]))
}

struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        Fixture {
            dir: tempfile::tempdir().unwrap(),
        }
    }
    fn p(&self, name: &str) -> String {
        self.dir.path().join(name).to_str().unwrap().to_owned()
    }
    /// Renders `input` to `name` with `extra` flags (no tags so the WAV is plain).
    fn render(&self, input: &str, name: &str, extra: &[&str]) -> Output {
        let (i, o) = (self.p(input), self.p(name));
        let mut a = vec!["render", &i, "-o", &o, "--tags", "none"];
        a.extend(extra);
        run_in(self.dir.path(), &a)
    }
}

#[test]
fn ogg_and_opus_are_written_with_their_bitrate_flags() {
    let f = Fixture::new();
    wav(Path::new(&f.p("in.wav")), 2, 440.0, None);
    let o = f.render("in.wav", "a.ogg", &["--vbr-quality", "3"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    assert_eq!(&std::fs::read(f.p("a.ogg")).unwrap()[..4], b"OggS");
    let o = f.render("in.wav", "b.bin", &["-t", "opus", "--bitrate", "64k"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let b = std::fs::read(f.p("b.bin")).unwrap();
    assert!(b.windows(8).any(|w| w == b"OpusHead"));
    let lossy_small = std::fs::metadata(f.p("b.bin")).unwrap().len();
    let o = f.render("in.wav", "c.opus", &["--bitrate", "192"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    assert!(std::fs::metadata(f.p("c.opus")).unwrap().len() > lossy_small);
}

#[test]
fn mp3_needs_the_feature_and_works_with_it() {
    let f = Fixture::new();
    wav(Path::new(&f.p("in.wav")), 2, 440.0, None);
    let o = f.render("in.wav", "a.mp3", &["--bitrate", "128k"]);
    if cfg!(feature = "mp3") {
        assert_eq!(code(&o), 0, "{}", err(&o));
        assert!(std::fs::metadata(f.p("a.mp3")).unwrap().len() > 1000);
    } else {
        assert_eq!(code(&o), 5, "{}", err(&o));
        assert!(err(&o).contains("mp3"), "{}", err(&o));
    }
}

#[test]
fn format_flag_conflicts_are_usage_errors() {
    let f = Fixture::new();
    wav(Path::new(&f.p("in.wav")), 1, 440.0, None);
    for extra in [
        &["-t", "ogg", "--bits", "24"][..],
        &["-t", "ogg", "--bitrate", "128k"][..],
        &["-t", "ogg", "--vbr-quality", "11"][..],
        &["-t", "opus", "--bitrate", "999k"][..],
        &["-t", "opus", "--bitrate", "fast"][..],
        &["-t", "mp3", "--bitrate", "100k"][..],
        &["-t", "mp3", "--bitrate", "128k", "--vbr-quality", "2"][..],
        &["-t", "wav", "--bitrate", "128k"][..],
        &["--eq", "1k"][..],
        &["--eq-preset", "nope"][..],
        &["--fade-in", "31"][..],
        &["--balance", "101"][..],
        &["--normalize=3"][..],
        &["--channel", "centre"][..],
        &["--repeat", "2", "--loop-count", "2"][..],
        &["--trainer"][..],
        &["--split-markers", "--loop", "0-1"][..],
    ] {
        let o = f.render("in.wav", "out.wav", extra);
        assert_eq!(code(&o), 2, "{extra:?}: {}", err(&o));
        assert!(!Path::new(&f.p("out.wav")).exists(), "{extra:?}");
    }
}

#[test]
fn channel_swap_and_left_move_the_signal() {
    let f = Fixture::new();
    wav(Path::new(&f.p("st.wav")), 2, 440.0, Some(1000.0));
    let o = f.render("st.wav", "plain.wav", &[]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let (l0, r0) = (
        channel_db(Path::new(&f.p("plain.wav")), 0),
        channel_db(Path::new(&f.p("plain.wav")), 1),
    );
    assert!((l0 - r0).abs() < 0.5, "{l0} {r0}");
    // `left` puts the left channel on both ears: the right ear gets the 440 Hz tone.
    let o = f.render("st.wav", "left.wav", &["--channel", "left"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let p = f.p("left.wav");
    assert_eq!(read(Path::new(&p)).1, 2);
    let (a, b) = (channel_db(Path::new(&p), 0), channel_db(Path::new(&p), 1));
    assert!((a - b).abs() < 0.5 && (a - l0).abs() < 1.0, "{a} {b} {l0}");
    // The right channel of `lo.wav` is silent (a 0 Hz sine). SPEC-PLAY-051: balance -100 puts
    // the left channel on both ears, +100 the silent right one; `swap` exchanges them.
    wav(Path::new(&f.p("lo.wav")), 2, 440.0, Some(0.0));
    let level = |name: &str, extra: &[&str]| {
        let o = f.render("lo.wav", name, extra);
        assert_eq!(code(&o), 0, "{}", err(&o));
        let p = f.p(name);
        (channel_db(Path::new(&p), 0), channel_db(Path::new(&p), 1))
    };
    let (a, b) = level("bl.wav", &["--balance", "-100"]);
    assert!(a > -30.0 && (a - b).abs() < 0.5, "{a} {b}");
    let (a, b) = level("br.wav", &["--balance", "100"]);
    assert!(a < -60.0 && b < -60.0, "{a} {b}");
    let (a, b) = level("sw.wav", &["--channel", "swap"]);
    assert!(a < -60.0 && b > -30.0, "{a} {b}");
}

#[test]
fn gain_eq_and_user_presets_change_the_level() {
    let f = Fixture::new();
    wav(Path::new(&f.p("in.wav")), 2, 1000.0, None);
    assert_eq!(code(&f.render("in.wav", "p.wav", &[])), 0);
    let plain = channel_db(Path::new(&f.p("p.wav")), 0);
    let o = f.render("in.wav", "g.wav", &["--gain", "-12"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let g = channel_db(Path::new(&f.p("g.wav")), 0);
    assert!((plain - g - 12.0).abs() < 1.5, "{plain} {g}");
    let o = f.render("in.wav", "e.wav", &["--eq", "1k:-12"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    assert!(plain - channel_db(Path::new(&f.p("e.wav")), 0) > 6.0);
    let o = f.render("in.wav", "pre.wav", &["--preamp", "-6"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    assert!((plain - channel_db(Path::new(&f.p("pre.wav")), 0) - 6.0).abs() < 1.0);
    // A user preset from the config file (SPEC-CLI-030 AC1 `[eq.presets.NAME]`).
    let cfg = f.p("config.toml");
    std::fs::write(
        &cfg,
        "[eq.presets.hush]\nbands = [0, 0, 0, 0, 0, -12, 0, 0, 0, 0]\npreamp = 0\n",
    )
    .unwrap();
    let o = f.render(
        "in.wav",
        "u.wav",
        &["--config", &cfg, "--eq-preset", "HUSH"],
    );
    assert_eq!(code(&o), 0, "{}", err(&o));
    assert!(plain - channel_db(Path::new(&f.p("u.wav")), 0) > 6.0);
}

#[test]
fn fades_and_normalize_shape_the_output() {
    let f = Fixture::new();
    wav(Path::new(&f.p("in.wav")), 2, 440.0, None);
    let o = f.render(
        "in.wav",
        "f.wav",
        &["--fade-in", "0.5", "--fade-out", "0.5s"],
    );
    assert_eq!(code(&o), 0, "{}", err(&o));
    let (s, _) = read(Path::new(&f.p("f.wav")));
    let at = |a: usize, b: usize| rms_db(s[a..b].iter().copied());
    assert!(at(0, 400) < at(7000, 7400) - 6.0);
    assert!(at(s.len() - 400, s.len()) < at(7000, 7400) - 6.0);
    assert!((at(7000, 8000) - at(8000, 9000)).abs() < 1.0);
    let o = f.render("in.wav", "n.wav", &["--normalize=-6"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let (s, _) = read(Path::new(&f.p("n.wav")));
    let peak = f64::from(s.iter().map(|v| v.unsigned_abs()).max().unwrap()) / 32768.0;
    assert!((20.0 * peak.log10() + 6.0).abs() < 0.3, "{peak}");
    // Without a value the level is -1 dBFS.
    let o = f.render("in.wav", "n1.wav", &["--normalize"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let (s, _) = read(Path::new(&f.p("n1.wav")));
    let peak = f64::from(s.iter().map(|v| v.unsigned_abs()).max().unwrap()) / 32768.0;
    assert!((20.0 * peak.log10() + 1.0).abs() < 0.3, "{peak}");
}

/// SPEC-PLAY-030 AC6: `--formant` / `--no-formant` reach the render's stretcher.
#[test]
fn formant_flag_changes_a_pitch_shifted_render() {
    let f = Fixture::new();
    wav(Path::new(&f.p("in.wav")), 2, 440.0, None);
    let o = f.render("in.wav", "a.wav", &["--pitch", "+5", "--no-formant"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let o = f.render("in.wav", "b.wav", &["--pitch", "+5", "--formant"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let (a, b) = (
        read(Path::new(&f.p("a.wav"))),
        read(Path::new(&f.p("b.wav"))),
    );
    assert_ne!(a.0, b.0);
}

#[test]
fn loop_count_is_a_repeat_and_the_trainer_renders_a_ramp() {
    let f = Fixture::new();
    wav(Path::new(&f.p("in.wav")), 4, 440.0, None);
    let frames = |n: &str| read(Path::new(&f.p(n))).0.len();
    let o = f.render("in.wav", "r.wav", &["--loop", "1-2", "--repeat", "3"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let o = f.render("in.wav", "c.wav", &["--loop", "1-2", "--loop-count", "3"]);
    assert_eq!(code(&o), 0, "{}", err(&o));
    assert_eq!(frames("r.wav"), frames("c.wav"));
    assert!(frames("r.wav").abs_diff(3 * RATE as usize) < 800);
    // 50 -> 100 % in 25-point steps, one pass per step, two at the target: 2 + 1.33 + 1 + 1 s.
    let o = f.render(
        "in.wav",
        "t.wav",
        &[
            "--loop",
            "1-2",
            "--trainer",
            "--trainer-start",
            "50",
            "--trainer-target",
            "100",
            "--trainer-step",
            "25",
            "--trainer-every",
            "1",
        ],
    );
    assert_eq!(code(&o), 0, "{}", err(&o));
    let want = (5.333 * f64::from(RATE)) as usize;
    // Stretcher look-ahead leaves -765 frames (-0.1 s at 8 kHz; -0.05 s at 2x in the render test).
    assert!(
        frames("t.wav").abs_diff(want) < 900,
        "{} {want}",
        frames("t.wav")
    );
}

#[test]
fn a_speed_list_makes_one_output_per_speed() {
    let f = Fixture::new();
    wav(Path::new(&f.p("in.wav")), 2, 440.0, None);
    std::fs::create_dir(f.p("out")).unwrap();
    let (i, d) = (f.p("in.wav"), f.p("out"));
    let o = run_in(
        f.dir.path(),
        &[
            "render",
            &i,
            "-o",
            &d,
            "--speed",
            "50,100,200",
            "--tags",
            "none",
        ],
    );
    assert_eq!(code(&o), 0, "{}", err(&o));
    for (name, frames) in [
        ("in-50.wav", 32000),
        ("in-100.wav", 16000),
        ("in-200.wav", 8000),
    ] {
        let n = read(&f.dir.path().join("out").join(name)).0.len();
        assert!(n.abs_diff(frames) < 8, "{name}: {n}");
    }
    // One file name for several speeds is refused.
    let o = f.render("in.wav", "x.wav", &["--speed", "50,100"]);
    assert_eq!(code(&o), 2, "{}", err(&o));
}

#[test]
fn split_markers_writes_one_file_per_region() {
    let f = Fixture::new();
    wav(Path::new(&f.p("in.wav")), 3, 440.0, None);
    let sess = f.p("s.json");
    std::fs::write(
        &sess,
        r#"{"format":"lento-session","version":1,"markers":[
            {"id":"a","t":1.0,"label":"verse"},{"id":"b","t":2.0,"label":"chorus"}]}"#,
    )
    .unwrap();
    let (i, d) = (f.p("in.wav"), f.p("parts"));
    let a = [
        "render",
        &i,
        "-o",
        &d,
        "--split-markers",
        "--session",
        &sess,
        "--tags",
        "none",
    ];
    // A lead region of exactly 1 s is not over 1 s: two files.
    let o = run_in(f.dir.path(), &a);
    assert_eq!(code(&o), 0, "{}", err(&o));
    let mut names: Vec<_> = std::fs::read_dir(&d)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["in-1-verse.wav", "in-2-chorus.wav"]);
    let n = read(&f.dir.path().join("parts/in-1-verse.wav")).0.len();
    assert!(n.abs_diff(RATE as usize) < 8, "{n}");
    // A second run refuses to overwrite and writes nothing new (exit 5).
    assert_eq!(code(&run_in(f.dir.path(), &a)), 5);
    // No markers: a usage error.
    let o = f.render("in.wav", "none", &["--split-markers", "--no-session"]);
    assert_eq!(code(&o), 2, "{}", err(&o));
}

#[test]
fn play_checks_the_effect_flags_before_opening_a_device() {
    let f = Fixture::new();
    wav(Path::new(&f.p("in.wav")), 1, 440.0, None);
    let i = f.p("in.wav");
    for extra in [
        &["--eq", "bad"][..],
        &["--speed", "50,60"][..],
        &["--eq-preset", "x"][..],
    ] {
        let mut a = vec!["play", &i, "--no-tui"];
        a.extend(extra);
        let o = run_in(f.dir.path(), &a);
        assert_eq!(code(&o), 2, "{extra:?}: {}", err(&o));
    }
}

/// M6-07e AC3: a fixed usage message is translated when the Swedish locale is active.
#[test]
fn usage_error_renders_in_swedish() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("in.wav");
    wav(&input, 1, 440.0, None);
    let out = dir.path().join("o.wav");
    let args = [
        "render",
        input.to_str().unwrap(),
        "-o",
        out.to_str().unwrap(),
        "--repeat",
        "2",
        "--loop-count",
        "3",
    ];
    let run = |lang: &str| {
        Command::new(env!("CARGO_BIN_EXE_lento"))
            .args(args)
            .env_clear()
            .env("HOME", dir.path())
            .env("XDG_CONFIG_HOME", dir.path().join("config"))
            .env("XDG_DATA_HOME", dir.path().join("data"))
            .env("LANG", lang)
            .output()
            .unwrap()
    };
    let (en, sv) = (run("C"), run("sv_SE.UTF-8"));
    assert_eq!(code(&en), 2);
    assert!(err(&en).contains("--repeat and --loop-count are the same: give one"));
    assert_eq!(code(&sv), 2);
    assert!(err(&sv).contains("--repeat och --loop-count betyder samma sak: ange en av dem"));
}
