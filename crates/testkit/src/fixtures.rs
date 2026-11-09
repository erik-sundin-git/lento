// SPDX-License-Identifier: GPL-3.0-or-later
//! Generated format fixtures (M1-05). Nothing is committed: each file is encoded on
//! first use from [`reference_signal`] with ffmpeg (and `fdkaac` for HE-AAC) from the
//! flake, into [`fixtures_dir`]. `cargo xtask fixtures` generates the whole set.
//!
//! ```no_run
//! let Some(path) = slowdown_testkit::fixture("mp3_cbr") else {
//!     return; // ffmpeg is unavailable; a message was printed
//! };
//! ```

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

/// Sample rate of every fixture (48 kHz avoids resampling for Opus).
pub const SAMPLE_RATE: u32 = 48_000;
/// Channels of every fixture.
pub const CHANNELS: usize = 2;
/// Length of every fixture after correct decoding: 10.000 s.
pub const FRAMES: usize = 480_000;

/// How one fixture is made: `program` with `args`, where `{in}` is the path of the
/// fixture named `input` and `{out}` the output path.
#[derive(Debug, Clone, Copy)]
pub struct Recipe {
    /// Name passed to [`fixture`].
    pub name: &'static str,
    /// File name inside [`fixtures_dir`]; the extension selects the container.
    pub file: &'static str,
    /// `ffmpeg` or `fdkaac`.
    pub program: &'static str,
    /// The fixture this one is encoded from.
    pub input: &'static str,
    /// Arguments, with `{in}` and `{out}` placeholders.
    pub args: &'static [&'static str],
}

macro_rules! ff {
    ($name:literal, $file:literal, $($arg:literal),*) => {
        Recipe { name: $name, file: $file, program: "ffmpeg", input: "ref",
                 args: &["-i", "{in}", $($arg,)* "{out}"] }
    };
}

/// The 15-format set from ADR 0002. The reference itself is `"ref"` (`ref_f32.wav`).
pub const RECIPES: &[Recipe] = &[
    ff!("wav16", "wav16.wav", "-c:a", "pcm_s16le"),
    ff!("wav24", "wav24.wav", "-c:a", "pcm_s24le"),
    ff!("flac", "flac.flac", "-c:a", "flac"),
    ff!("aiff", "aiff.aiff", "-c:a", "pcm_s16be"),
    ff!("alac", "alac.m4a", "-c:a", "alac"),
    ff!(
        "mp3_cbr",
        "mp3_cbr.mp3",
        "-c:a",
        "libmp3lame",
        "-b:a",
        "192k"
    ),
    ff!("mp3_vbr", "mp3_vbr.mp3", "-c:a", "libmp3lame", "-q:a", "2"),
    ff!("vorbis", "vorbis.ogg", "-c:a", "libvorbis", "-q:a", "5"),
    ff!("vorbis_mka", "vorbis.mka", "-c:a", "libvorbis", "-q:a", "5"),
    ff!("opus", "opus.opus", "-c:a", "libopus", "-b:a", "128k"),
    ff!("opus_webm", "opus.webm", "-c:a", "libopus", "-b:a", "128k"),
    ff!("aac_lc", "aac_lc.m4a", "-c:a", "aac", "-b:a", "192k"),
    ff!(
        "aac_lc_adts",
        "aac_lc_adts.aac",
        "-c:a",
        "aac",
        "-b:a",
        "192k",
        "-f",
        "adts"
    ),
    // FFmpeg's native AAC encoder is LC-only, so HE-AAC v1 (SBR) uses the FDK CLI.
    Recipe {
        name: "he_aac",
        file: "he_aac.m4a",
        program: "fdkaac",
        input: "wav16",
        args: &["--silent", "-p", "5", "-b", "64000", "-o", "{out}", "{in}"],
    },
    // A black H.264 video track plus AAC-LC audio.
    Recipe {
        name: "video_aac",
        file: "video_aac.mp4",
        program: "ffmpeg",
        input: "ref",
        args: &[
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=320x240:r=25:d=10",
            "-i",
            "{in}",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "-c:a",
            "aac",
            "-b:a",
            "192k",
            "-shortest",
            "{out}",
        ],
    },
];

/// The reference signal, interleaved stereo at [`SAMPLE_RATE`], [`FRAMES`] long:
/// [`crate::signal::stereo_pattern`]. `ref_f32.wav` holds exactly these samples.
pub fn reference_signal() -> Vec<f32> {
    crate::signal::stereo_pattern(SAMPLE_RATE, FRAMES as f64 / f64::from(SAMPLE_RATE))
}

/// Why a fixture could not be generated.
#[derive(Debug)]
pub enum FixtureError {
    /// The named program is not on `PATH` (run inside `nix develop`).
    ToolMissing(&'static str),
    /// The program ran and failed, or the file system failed.
    Failed(String),
}

impl std::fmt::Display for FixtureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ToolMissing(p) => write!(f, "`{p}` not found on PATH (use `nix develop`)"),
            Self::Failed(e) => f.write_str(e),
        }
    }
}

impl std::error::Error for FixtureError {}

/// Where fixtures live: `$SLOWDOWN_FIXTURES`, else `$CARGO_TARGET_DIR/fixtures`,
/// else `<workspace>/target/fixtures`.
pub fn fixtures_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("SLOWDOWN_FIXTURES") {
        return dir.into();
    }
    if let Some(dir) = std::env::var_os("CARGO_TARGET_DIR") {
        return PathBuf::from(dir).join("fixtures");
    }
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    // crates/testkit -> workspace root.
    let root = manifest.ancestors().nth(2).unwrap_or(manifest);
    root.join("target").join("fixtures")
}

/// Path of fixture `name` (`"ref"` or a [`RECIPES`] name), generated on first use.
///
/// When ffmpeg or fdkaac is missing it prints why and returns `None`, so the test can
/// return early. Set `SLOWDOWN_REQUIRE_FIXTURES=1` (CI) to panic instead.
///
/// # Panics
/// On an unknown name, or when a tool is present but fails.
#[track_caller]
pub fn fixture(name: &str) -> Option<PathBuf> {
    match generate(&fixtures_dir(), name) {
        Ok(path) => Some(path),
        Err(FixtureError::ToolMissing(p))
            if std::env::var_os("SLOWDOWN_REQUIRE_FIXTURES").is_none() =>
        {
            eprintln!(
                "skipping: fixture `{name}` needs `{p}`, which is not on PATH. \
                 Run the tests inside `nix develop`, or `nix develop -c cargo xtask fixtures`."
            );
            None
        }
        Err(e) => panic!("fixture `{name}`: {e}"),
    }
}

/// Generate fixture `name` in `dir` unless it already exists, and return its path.
/// Safe to call from parallel threads and processes: each file is written under a
/// temporary name and renamed into place.
///
/// # Panics
/// On an unknown name.
pub fn generate(dir: &Path, name: &str) -> Result<PathBuf, FixtureError> {
    static LOCK: Mutex<()> = Mutex::new(());
    let recipe = RECIPES.iter().find(|r| r.name == name);
    let file = match recipe {
        Some(r) => r.file,
        None if name == "ref" => "ref_f32.wav",
        None => panic!("unknown fixture `{name}`; see testkit::fixtures::RECIPES"),
    };
    let path = dir.join(file);
    if path.exists() {
        return Ok(path);
    }
    let input = recipe.map(|r| generate(dir, r.input)).transpose()?;
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if path.exists() {
        return Ok(path);
    }
    std::fs::create_dir_all(dir).map_err(|e| fail(dir, e))?;
    let tmp = dir.join(format!(".tmp-{}-{file}", std::process::id()));
    match (recipe, input) {
        (Some(r), Some(input)) => {
            let args = r.args.iter().map(|a| match *a {
                "{in}" => input.as_os_str(),
                "{out}" => tmp.as_os_str(),
                a => std::ffi::OsStr::new(a),
            });
            run(
                r.program,
                Command::new(r.program).args(quiet(r.program)).args(args),
                None,
            )?;
        }
        _ => {
            let bytes: Vec<u8> = reference_signal()
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect();
            let mut cmd = Command::new("ffmpeg");
            cmd.args(quiet("ffmpeg"))
                .args(["-f", "f32le", "-ar", "48000", "-ac", "2", "-i", "pipe:0"])
                .args(["-c:a", "pcm_f32le"])
                .arg(&tmp);
            run("ffmpeg", &mut cmd, Some(&bytes))?;
        }
    }
    std::fs::rename(&tmp, &path).map_err(|e| fail(&path, e))?;
    Ok(path)
}

/// Generate every fixture in `dir` and return their paths, the reference first.
pub fn generate_all(dir: &Path) -> Result<Vec<PathBuf>, FixtureError> {
    std::iter::once("ref")
        .chain(RECIPES.iter().map(|r| r.name))
        .map(|name| generate(dir, name))
        .collect()
}

fn quiet(program: &str) -> &'static [&'static str] {
    if program == "ffmpeg" {
        &["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]
    } else {
        &[]
    }
}

fn fail(path: &Path, e: std::io::Error) -> FixtureError {
    FixtureError::Failed(format!("{}: {e}", path.display()))
}

fn run(program: &'static str, cmd: &mut Command, stdin: Option<&[u8]>) -> Result<(), FixtureError> {
    cmd.stdin(if stdin.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    let mut child = cmd.spawn().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => FixtureError::ToolMissing(program),
        _ => FixtureError::Failed(format!("{program}: {e}")),
    })?;
    if let (Some(bytes), Some(mut pipe)) = (stdin, child.stdin.take()) {
        pipe.write_all(bytes)
            .map_err(|e| FixtureError::Failed(format!("{program} stdin: {e}")))?;
    }
    let status = child
        .wait()
        .map_err(|e| FixtureError::Failed(format!("{program}: {e}")))?;
    if status.success() {
        Ok(())
    } else {
        Err(FixtureError::Failed(format!("{cmd:?} failed ({status})")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh directory, so these tests never touch the shared fixture set.
    fn scratch(tag: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("slowdown-fixtures-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn reference_wav_holds_the_reference_signal() {
        let dir = scratch("ref");
        let path = match generate(&dir, "ref") {
            Err(FixtureError::ToolMissing(p)) => return eprintln!("skipping: no {p}"),
            r => r.expect("ffmpeg converts the reference"),
        };
        let wav = std::fs::read(path).expect("readable");
        let expected: Vec<u8> = reference_signal()
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        assert_eq!(expected.len(), FRAMES * CHANNELS * 4);
        assert!(
            wav.ends_with(&expected),
            "the data chunk must be the exact samples"
        );
        // A second call reuses the file and a derived fixture builds on it.
        assert!(generate(&dir, "ref").is_ok());
        let wav16 = generate(&dir, "wav16").expect("ffmpeg encodes wav16");
        let len = std::fs::metadata(wav16).expect("exists").len() as usize;
        assert!(
            (FRAMES * CHANNELS * 2..FRAMES * CHANNELS * 2 + 256).contains(&len),
            "{len}"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_missing_program_means_skip() {
        let r = run(
            "slowdown-no-such-tool",
            &mut Command::new("slowdown-no-such-tool"),
            None,
        );
        assert!(matches!(
            r,
            Err(FixtureError::ToolMissing("slowdown-no-such-tool"))
        ));
    }

    #[test]
    #[should_panic(expected = "unknown fixture `mp4`")]
    fn unknown_name_panics() {
        let _ = generate(&scratch("unknown"), "mp4");
    }

    #[test]
    fn names_and_files_are_unique() {
        assert_eq!(RECIPES.len(), 15);
        for (i, a) in RECIPES.iter().enumerate() {
            for b in &RECIPES[i + 1..] {
                assert!(a.name != b.name && a.file != b.file, "{a:?} / {b:?}");
            }
        }
    }
}
