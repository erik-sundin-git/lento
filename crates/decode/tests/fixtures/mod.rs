// SPDX-License-Identifier: GPL-3.0-or-later
//! Private fixture generator for the decode tests: ffmpeg (from the flake) encodes one
//! synthetic signal into every format. Nothing is committed.
//! TODO(M1-05): switch to testkit::fixture

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

/// 10 s at 48 kHz.
pub const FRAMES: usize = 480_000;
/// The click in the left channel.
pub const CLICK_FRAME: usize = 48_000;

/// L = 440 Hz + chirp + click, R = 660 Hz + chirp (as in `spikes/symphonia/gen-fixtures.sh`).
const SIGNAL: &str = "aevalsrc=exprs='0.3*sin(2*PI*440*t)+0.3*sin(2*PI*(100*t+250*t*t))\
+0.6*eq(n\\,48000)|0.3*sin(2*PI*660*t)+0.3*sin(2*PI*(100*t+250*t*t))':s=48000:d=10";

/// `(file, ffmpeg args after the input)`. `ref_f32.wav` is the reference.
const SET: &[(&str, &[&str])] = &[
    ("wav16.wav", &["-c:a", "pcm_s16le"]),
    ("wav24.wav", &["-c:a", "pcm_s24le"]),
    (
        "flac.flac",
        &[
            "-c:a",
            "flac",
            "-metadata",
            "title=Flac Song",
            "-metadata",
            "artist=Someone",
        ],
    ),
    ("aiff.aiff", &["-c:a", "pcm_s16be"]),
    ("alac.m4a", &["-c:a", "alac"]),
    (
        "mp3_cbr.mp3",
        &[
            "-c:a",
            "libmp3lame",
            "-b:a",
            "192k",
            "-metadata",
            "title=Mp3 Song",
            "-metadata",
            "artist=Someone Else",
        ],
    ),
    ("mp3_vbr.mp3", &["-c:a", "libmp3lame", "-q:a", "2"]),
    ("vorbis.ogg", &["-c:a", "libvorbis", "-q:a", "5"]),
    ("aac_lc.m4a", &["-c:a", "aac", "-b:a", "192k"]),
    ("opus.opus", &["-c:a", "libopus", "-b:a", "128k"]),
    ("vorbis.mka", &["-c:a", "libvorbis", "-q:a", "5"]),
    ("short.wav", &["-t", "0.1", "-c:a", "pcm_s16le"]),
];

fn run(cmd: &mut Command) -> bool {
    cmd.stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn generate(dir: &Path) -> bool {
    let ff = |args: &[&str]| {
        run(Command::new("ffmpeg")
            .args(["-hide_banner", "-loglevel", "error", "-y"])
            .args(args)
            .current_dir(dir))
    };
    let reference = dir.join("ref_f32.wav");
    if !reference.exists()
        && !ff(&[
            "-f",
            "lavfi",
            "-i",
            SIGNAL,
            "-c:a",
            "pcm_f32le",
            "ref_f32.wav",
        ])
    {
        return false;
    }
    for (name, args) in SET {
        if !dir.join(name).exists() {
            let mut a = vec!["-i", "ref_f32.wav"];
            a.extend_from_slice(args);
            a.push(name);
            if !ff(&a) {
                return false;
            }
        }
    }
    // HE-AAC needs the standalone FDK CLI (ffmpeg's encoder is LC-only); optional.
    if !dir.join("he_aac.m4a").exists() {
        let _ = run(Command::new("fdkaac")
            .args([
                "--silent",
                "-p",
                "5",
                "-b",
                "64000",
                "-o",
                "he_aac.m4a",
                "wav16.wav",
            ])
            .current_dir(dir));
    }
    true
}

/// The fixture directory, or `None` (test skipped) when ffmpeg is unavailable.
pub fn dir() -> Option<&'static Path> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("decode-fixtures");
        std::fs::create_dir_all(&d).ok()?;
        if generate(&d) {
            Some(d)
        } else {
            eprintln!("SKIP: ffmpeg not found or failed; run the tests in `nix develop`");
            None
        }
    })
    .as_deref()
}

/// Path of one fixture, or `None` to skip.
pub fn fixture(name: &str) -> Option<PathBuf> {
    dir().map(|d| d.join(name)).filter(|p| p.exists())
}
