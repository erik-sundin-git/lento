// SPDX-License-Identifier: GPL-3.0-or-later
//! Generated format fixtures (M1-05). Nothing is committed: each file is encoded on
//! first use from [`reference_signal`] with ffmpeg (and `fdkaac` for HE-AAC) from the
//! flake, into [`fixtures_dir`]. `cargo xtask fixtures` generates the whole set.
//!
//! File names carry a hash of the recipe chain and [`GENERATOR_VERSION`]
//! (`mp3_cbr-1a2b3c4d.mp3`), so changing a recipe produces a new file instead of
//! reusing a stale one. Bump [`GENERATOR_VERSION`] when [`reference_signal`] or the
//! generation code changes. ffmpeg writes with `bitexact` flags and no metadata, so
//! the files don't embed tool versions.
//!
//! ```no_run
//! let Some(path) = lento_testkit::fixture("mp3_cbr") else {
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

/// Bump when [`reference_signal`] or the way fixtures are generated changes.
pub const GENERATOR_VERSION: u32 = 1;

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
    /// The fixture this one is encoded from; empty for the reference, which reads
    /// [`reference_signal`] from stdin.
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

/// A 10 s black 320x240 video plus the reference audio; `$vc` are the video codec args,
/// `$ac` the audio codec args.
macro_rules! video {
    ($name:literal, $file:literal, [$($vc:literal),*], [$($ac:literal),*]) => {
        Recipe { name: $name, file: $file, program: "ffmpeg", input: "ref",
                 args: &["-f", "lavfi", "-i", "color=c=black:s=320x240:r=25:d=10", "-i", "{in}",
                         $($vc,)* $($ac,)* "-shortest", "{out}"] }
    };
}

/// The reference: [`reference_signal`] as 32-bit float WAV, exactly.
pub const REFERENCE: Recipe = Recipe {
    name: "ref",
    file: "ref_f32.wav",
    program: "ffmpeg",
    input: "",
    args: &[
        "-f",
        "f32le",
        "-ar",
        "48000",
        "-ac",
        "2",
        "-i",
        "pipe:0",
        "-c:a",
        "pcm_f32le",
        "{out}",
    ],
};

/// The 15-format set from ADR 0002 plus the decode extras (M1-04), all derived from
/// [`REFERENCE`] (`"ref"`).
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
    // 2.5 ms frames: the 312-frame pre-skip spans several packets, not just the first.
    ff!(
        "opus_short_frames",
        "opus_short_frames.opus",
        "-c:a",
        "libopus",
        "-b:a",
        "128k",
        "-frame_duration",
        "2.5"
    ),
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
    // Decode extras (M1-04): tags, a too-short file, and MP3 without a LAME/Xing tag plus
    // ffmpeg's own decode of it as the trim reference.
    ff!(
        "mp3_tagged",
        "mp3_tagged.mp3",
        "-c:a",
        "libmp3lame",
        "-b:a",
        "192k",
        "-metadata",
        "title=Mp3 Song",
        "-metadata",
        "artist=Someone Else"
    ),
    ff!(
        "flac_tagged",
        "flac_tagged.flac",
        "-c:a",
        "flac",
        "-metadata",
        "title=Flac Song",
        "-metadata",
        "artist=Someone"
    ),
    ff!("short_wav", "short.wav", "-t", "0.1", "-c:a", "pcm_s16le"),
    ff!(
        "mp3_noxing",
        "mp3_noxing.mp3",
        "-c:a",
        "libmp3lame",
        "-b:a",
        "192k",
        "-write_xing",
        "0"
    ),
    Recipe {
        name: "mp3_noxing_ffdec",
        file: "mp3_noxing_ffdec.wav",
        program: "ffmpeg",
        input: "mp3_noxing",
        args: &["-i", "{in}", "-c:a", "pcm_f32le", "{out}"],
    },
    // AAC trims (M1-04b): AAC-LC from the FDK CLI, which records its 2048-frame delay only in
    // `iTunSMPB` (no edit list), and HE-AAC remuxed by FFmpeg, which states the 48 kHz output
    // rate in `mdhd` (the implicit-SBR check compares it with the 24 kHz core rate).
    Recipe {
        name: "aac_lc_fdk",
        file: "aac_lc_fdk.m4a",
        program: "fdkaac",
        input: "wav16",
        args: &["--silent", "-p", "2", "-b", "192000", "-o", "{out}", "{in}"],
    },
    Recipe {
        name: "he_aac_ffmux",
        file: "he_aac_ffmux.m4a",
        program: "ffmpeg",
        input: "he_aac",
        args: &["-i", "{in}", "-c", "copy", "{out}"],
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
    video!(
        "video_mov",
        "video_aac.mov",
        ["-c:v", "libx264", "-pix_fmt", "yuv420p"],
        ["-c:a", "aac", "-b:a", "192k"]
    ),
    video!(
        "video_m4v",
        "video_aac.m4v",
        ["-c:v", "libx264", "-pix_fmt", "yuv420p"],
        ["-c:a", "aac", "-b:a", "192k"]
    ),
    video!(
        "video_mkv",
        "video_aac.mkv",
        ["-c:v", "libx264", "-pix_fmt", "yuv420p"],
        ["-c:a", "aac", "-b:a", "192k"]
    ),
    video!(
        "video_webm",
        "video_opus.webm",
        ["-c:v", "libvpx", "-b:v", "100k"],
        ["-c:a", "libopus", "-b:a", "128k"]
    ),
    // Video only: no audio track at all.
    Recipe {
        name: "video_silent",
        file: "video_silent.mp4",
        program: "ffmpeg",
        input: "ref", // unused: the video has no audio
        args: &[
            "-f",
            "lavfi",
            "-i",
            "color=c=black:s=320x240:r=25:d=10",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
            "{out}",
        ],
    },
    // WMA (ASF): refused with the "needs FFmpeg" error.
    ff!("wma", "wma.wma", "-c:a", "wmav2"),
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

/// Where fixtures live: `$LENTO_FIXTURES`, else `$CARGO_TARGET_DIR/fixtures`,
/// else `<workspace>/target/fixtures`.
pub fn fixtures_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("LENTO_FIXTURES") {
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
/// return early. Set `LENTO_REQUIRE_FIXTURES=1` (CI) to panic instead.
///
/// # Panics
/// On an unknown name, or when a tool is present but fails.
#[track_caller]
pub fn fixture(name: &str) -> Option<PathBuf> {
    match generate(&fixtures_dir(), name) {
        Ok(path) => Some(path),
        Err(FixtureError::ToolMissing(p))
            if std::env::var_os("LENTO_REQUIRE_FIXTURES").is_none() =>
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

fn lookup(name: &str) -> &'static Recipe {
    if name == REFERENCE.name {
        return &REFERENCE;
    }
    RECIPES
        .iter()
        .find(|r| r.name == name)
        .unwrap_or_else(|| panic!("unknown fixture `{name}`; see testkit::fixtures::RECIPES"))
}

/// FNV-1a hash of the recipe, its inputs' recipes and [`GENERATOR_VERSION`].
fn recipe_hash(r: &Recipe) -> u64 {
    let fnv = |h: u64, bytes: &[u8]| {
        bytes
            .iter()
            .fold(h, |h, &b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
    };
    let mut h = fnv(0xcbf2_9ce4_8422_2325, &GENERATOR_VERSION.to_le_bytes());
    for part in [r.name, r.program].iter().chain(r.args) {
        h = fnv(fnv(h, part.as_bytes()), &[0]);
    }
    if r.input.is_empty() {
        // The root recipe also depends on the generated signal itself, so a change to
        // `stereo_pattern` invalidates every fixture without a manual version bump.
        static SIGNAL_HASH: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
        let sig = *SIGNAL_HASH.get_or_init(|| {
            reference_signal()
                .iter()
                .fold(0xcbf2_9ce4_8422_2325, |h, s| fnv(h, &s.to_le_bytes()))
        });
        fnv(h, &sig.to_le_bytes())
    } else {
        fnv(h, &recipe_hash(lookup(r.input)).to_le_bytes())
    }
}

/// File name of a recipe's output: `<stem>-<hash>.<ext>`.
fn file_name(r: &Recipe) -> String {
    let (stem, ext) = r.file.rsplit_once('.').unwrap_or((r.file, "bin"));
    format!("{stem}-{:08x}.{ext}", recipe_hash(r) as u32)
}

/// Generate fixture `name` in `dir` unless it already exists, and return its path.
/// Safe to call from parallel threads and processes: each file is written under a
/// temporary name and renamed into place; a failed encode leaves no file behind.
///
/// # Panics
/// On an unknown name.
pub fn generate(dir: &Path, name: &str) -> Result<PathBuf, FixtureError> {
    build(dir, lookup(name))
}

/// A cached fixture is used only when non-empty: a crash (or a lost power) can leave a
/// 0-byte file behind, which would otherwise be reused for good.
fn usable(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.len() > 0)
}

fn build(dir: &Path, r: &Recipe) -> Result<PathBuf, FixtureError> {
    static LOCK: Mutex<()> = Mutex::new(());
    let file = file_name(r);
    let path = dir.join(&file);
    if usable(&path) {
        return Ok(path);
    }
    let input = if r.input.is_empty() {
        None
    } else {
        Some(generate(dir, r.input)?)
    };
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if usable(&path) {
        return Ok(path);
    }
    std::fs::create_dir_all(dir).map_err(|e| fail(dir, e))?;
    let tmp = dir.join(format!(".tmp-{}-{file}", std::process::id()));
    let ffmpeg = r.program == "ffmpeg";
    let mut cmd = Command::new(r.program);
    if ffmpeg {
        cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]);
    }
    for arg in r.args {
        match *arg {
            "{in}" => cmd.arg(input.as_deref().unwrap_or(Path::new(""))),
            "{out}" if ffmpeg => cmd
                .args([
                    "-map_metadata",
                    "-1",
                    "-fflags",
                    "+bitexact",
                    "-flags",
                    "+bitexact",
                ])
                .arg(&tmp),
            "{out}" => cmd.arg(&tmp),
            a => cmd.arg(a),
        };
    }
    let stdin: Option<Vec<u8>> = r.input.is_empty().then(|| {
        reference_signal()
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect()
    });
    if let Err(e) = run(r.program, &mut cmd, stdin.as_deref()) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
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
    // Write stdin, then always wait, so the child has finished touching files on return.
    let written = match (stdin, child.stdin.take()) {
        (Some(bytes), Some(mut pipe)) => pipe.write_all(bytes),
        _ => Ok(()),
    };
    let status = child
        .wait()
        .map_err(|e| FixtureError::Failed(format!("{program}: {e}")))?;
    if status.success() {
        written.map_err(|e| FixtureError::Failed(format!("{program} stdin: {e}")))?;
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
        let dir = std::env::temp_dir().join(format!("lento-fixtures-{tag}-{}", std::process::id()));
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
            "lento-no-such-tool",
            &mut Command::new("lento-no-such-tool"),
            None,
        );
        assert!(matches!(
            r,
            Err(FixtureError::ToolMissing("lento-no-such-tool"))
        ));
    }

    /// Review regression: a changed recipe gets a new file, never the stale one.
    #[test]
    fn file_names_follow_the_recipe() {
        let r = *lookup("mp3_cbr");
        let name = file_name(&r);
        assert!(
            name.starts_with("mp3_cbr-") && name.ends_with(".mp3"),
            "{name}"
        );
        let changed = Recipe {
            args: &["-i", "{in}", "-c:a", "libmp3lame", "-b:a", "320k", "{out}"],
            ..r
        };
        assert_ne!(file_name(&changed), name);
        let wav16 = file_name(lookup("wav16"));
        assert_ne!(file_name(lookup("he_aac")), wav16);
        assert_eq!(file_name(lookup("wav16")), wav16, "stable");
    }

    /// Review regression: a failed encode leaves no temporary file behind.
    #[cfg(unix)]
    #[test]
    fn failed_encode_leaves_nothing() {
        let dir = scratch("fail");
        let broken = Recipe {
            name: "broken",
            file: "broken.wav",
            program: "sh",
            input: "",
            args: &["-c", "touch \"$0\"; exit 1", "{out}"],
        };
        assert!(matches!(build(&dir, &broken), Err(FixtureError::Failed(_))));
        let left: Vec<_> = std::fs::read_dir(&dir).expect("dir exists").collect();
        assert!(left.is_empty(), "{left:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    #[should_panic(expected = "unknown fixture `mp4`")]
    fn unknown_name_panics() {
        let _ = generate(&scratch("unknown"), "mp4");
    }

    #[test]
    fn names_and_files_are_unique() {
        assert_eq!(
            RECIPES.len(),
            29,
            "the ADR 0002 set (15) plus 8 decode extras and 6 input-format fixtures (M4-21)"
        );
        for (i, a) in RECIPES.iter().enumerate() {
            for b in &RECIPES[i + 1..] {
                assert!(a.name != b.name && a.file != b.file, "{a:?} / {b:?}");
            }
        }
    }
}
