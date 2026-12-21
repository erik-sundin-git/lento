// SPDX-License-Identifier: GPL-3.0-or-later
//! External stem backends: the user's installed `demucs` or `audio-separator` CLI, run as a
//! subprocess on a temp WAV. Desktop only (needs a subprocess).

use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

use lento_decode::Pcm;

use crate::{Stem, StemAudio, StemError, StemName, StemSeparator, Stems};

/// Largest length difference (frames) between a tool's output and the input that is
/// trimmed or zero-padded; anything bigger is an error.
const MAX_LENGTH_SLACK: usize = 16;
const TICK: Duration = Duration::from_millis(50);
const REPORT_EVERY: Duration = Duration::from_secs(1);
const AUDIO_EXTS: [&str; 5] = ["wav", "flac", "mp3", "ogg", "m4a"];

/// Which external CLI to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExternalTool {
    Demucs,
    AudioSeparator,
}

impl ExternalTool {
    /// Executable name looked up on the search path.
    pub fn program_name(self) -> &'static str {
        match self {
            Self::Demucs => "demucs",
            Self::AudioSeparator => "audio-separator",
        }
    }
}

/// A lead/backing second-pass profile (ADR 0011): an `audio-separator` model run on the
/// `vocals` stem, whose `Vocals` / `Instrumental` outputs become `lead` / `backing`.
/// User-installed only: no weights are fetched or bundled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeadBackingProfile {
    /// Model file name passed as `-m`.
    pub model: &'static str,
    /// Extra command-line arguments.
    pub extra_args: &'static [&'static str],
}

/// The default profile: mel-band RoFormer karaoke (about 12 min per audio-minute on 4 CPU
/// cores, so a cached background job; a GPU is recommended).
pub const LEAD_BACKING_DEFAULT: LeadBackingProfile = LeadBackingProfile {
    model: "mel_band_roformer_karaoke_aufr33_viperx_sdr_10.1956.ckpt",
    extra_args: &["--mdxc_overlap", "2"],
};

/// "Fast, lower quality": about real time on CPU.
pub const LEAD_BACKING_FAST: LeadBackingProfile = LeadBackingProfile {
    model: "UVR_MDXNET_KARA_2.onnx",
    extra_args: &[],
};

/// All lead/backing profiles, the default first.
pub const LEAD_BACKING_PROFILES: &[LeadBackingProfile] = &[LEAD_BACKING_DEFAULT, LEAD_BACKING_FAST];

/// The profile for model file name `model`.
pub fn lead_backing_profile(model: &str) -> Option<&'static LeadBackingProfile> {
    LEAD_BACKING_PROFILES.iter().find(|p| p.model == model)
}

/// Output name to the stem name it gets in a lead/backing split (matched by name, never by
/// file order). Anything else is an error.
fn lead_backing_name(name: &str) -> Option<&'static str> {
    match name {
        "vocals" => Some("lead"),
        "instrumental" => Some("backing"),
        _ => None,
    }
}

/// Runs an external separation tool. The stem list is only known after a run, so
/// `stem_names()` is empty.
#[derive(Debug)]
pub struct ExternalSeparator {
    tool: ExternalTool,
    model: String,
    program: PathBuf,
    id: String,
    extra_args: Vec<String>,
    lead_backing: bool,
}

impl ExternalSeparator {
    /// Find the tool on the process `PATH`. `model` is passed as `-n` (demucs) or `-m`
    /// (audio-separator); empty means the tool's default.
    pub fn new(tool: ExternalTool, model: &str) -> Result<Self, StemError> {
        let path = std::env::var_os("PATH").unwrap_or_default();
        Self::with_search_path(tool, model, &path)
    }

    /// Like [`new`](Self::new) with an explicit search path (`PATH` syntax).
    pub fn with_search_path(
        tool: ExternalTool,
        model: &str,
        search_path: &OsStr,
    ) -> Result<Self, StemError> {
        let name = tool.program_name();
        let program = find_on_path(name, search_path).ok_or_else(|| {
            StemError::Model(format!(
                "`{name}` was not found on PATH; install it or choose another stem backend"
            ))
        })?;
        Ok(Self {
            tool,
            model: model.to_owned(),
            program,
            id: format!("external-{name}-{model}"),
            extra_args: Vec::new(),
            lead_backing: false,
        })
    }

    /// A lead/backing second-pass separator (`audio-separator` with a [`LeadBackingProfile`]).
    /// Its stems are named `lead` and `backing`; any other output name is an error.
    pub fn lead_backing(model: &str) -> Result<Self, StemError> {
        let path = std::env::var_os("PATH").unwrap_or_default();
        Self::lead_backing_with_search_path(model, &path)
    }

    /// Like [`lead_backing`](Self::lead_backing) with an explicit search path.
    pub fn lead_backing_with_search_path(
        model: &str,
        search_path: &OsStr,
    ) -> Result<Self, StemError> {
        let profile = lead_backing_profile(model)
            .ok_or_else(|| StemError::UnknownModel(model.to_owned()))?;
        let mut s = Self::with_search_path(ExternalTool::AudioSeparator, model, search_path)?;
        s.extra_args = profile.extra_args.iter().map(|a| (*a).to_owned()).collect();
        s.lead_backing = true;
        Ok(s)
    }

    fn command(&self, input: &Path, out_dir: &Path) -> Command {
        let mut cmd = Command::new(&self.program);
        match self.tool {
            ExternalTool::Demucs => {
                if !self.model.is_empty() {
                    cmd.arg("-n").arg(&self.model);
                }
                cmd.arg("-o").arg(out_dir).arg(input);
            }
            ExternalTool::AudioSeparator => {
                cmd.arg(input).arg("--output_dir").arg(out_dir);
                if !self.model.is_empty() {
                    cmd.arg("-m").arg(&self.model);
                }
                cmd.args(&self.extra_args);
            }
        }
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());
        cmd
    }
}

fn find_on_path(name: &str, search_path: &OsStr) -> Option<PathBuf> {
    std::env::split_paths(search_path)
        .map(|d| d.join(name))
        .find(|p| is_executable(p))
}

fn is_executable(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        p.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        p.is_file()
    }
}

/// Temp directory removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new() -> std::io::Result<Self> {
        static N: AtomicU32 = AtomicU32::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.subsec_nanos());
        let p = std::env::temp_dir().join(format!(
            "lento-stems-{}-{nanos}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&p)?;
        Ok(Self(p))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

enum Msg {
    Percent(f32),
    Line(String),
}

/// Reads stderr, splitting on `\r` and `\n` (tqdm redraws with `\r`), and sends parsed
/// percentages and the other text lines.
fn spawn_stderr_reader(mut stderr: impl Read + Send + 'static) -> mpsc::Receiver<Msg> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let send = |line: &mut Vec<u8>| -> bool {
            if line.is_empty() {
                return true;
            }
            let text = String::from_utf8_lossy(line).into_owned();
            line.clear();
            match parse_percent(&text) {
                Some(p) => tx.send(Msg::Percent(p)).is_ok(),
                None => tx.send(Msg::Line(text)).is_ok(),
            }
        };
        let mut buf = [0u8; 4096];
        let mut line = Vec::new();
        loop {
            match stderr.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    for &b in &buf[..n] {
                        if b == b'\r' || b == b'\n' {
                            if !send(&mut line) {
                                return;
                            }
                        } else {
                            line.push(b);
                        }
                    }
                }
            }
        }
        send(&mut line);
    });
    rx
}

/// Last `NN%` / `NN.N%` in `text`, as a fraction in 0..=1.
fn parse_percent(text: &str) -> Option<f32> {
    let mut best = None;
    for (i, _) in text.match_indices('%') {
        let digits: String = text[..i]
            .chars()
            .rev()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        if let Ok(v) = digits.parse::<f32>() {
            best = Some((v / 100.0).clamp(0.0, 1.0));
        }
    }
    best
}

fn kill(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn collect_audio(dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for e in std::fs::read_dir(dir)? {
        let p = e?.path();
        if p.is_dir() {
            collect_audio(&p, out)?;
        } else if p
            .extension()
            .and_then(OsStr::to_str)
            .is_some_and(|x| AUDIO_EXTS.contains(&x.to_ascii_lowercase().as_str()))
        {
            out.push(p);
        }
    }
    Ok(())
}

/// Stem name from an output file. audio-separator writes `song_(Bass)_model.wav`: the
/// first parenthesised word is the name (lower-cased, spaces to `_`).
fn stem_name(tool: ExternalTool, path: &Path) -> String {
    let stem = path.file_stem().and_then(OsStr::to_str).unwrap_or("stem");
    if tool == ExternalTool::AudioSeparator
        && let (Some(a), Some(b)) = (stem.find('('), stem.find(')'))
        && a + 1 < b
    {
        return stem[a + 1..b].trim().to_lowercase().replace(' ', "_");
    }
    stem.to_owned()
}

fn write_input(pcm: &Pcm, path: &Path) -> Result<(), StemError> {
    let spec = hound::WavSpec {
        channels: pcm.channels(),
        sample_rate: pcm.sample_rate(),
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let io = |e: hound::Error| StemError::Model(format!("writing temp WAV: {e}"));
    let mut w = hound::WavWriter::create(path, spec).map_err(io)?;
    for s in pcm.to_interleaved() {
        w.write_sample(s).map_err(io)?;
    }
    w.finalize().map_err(io)
}

fn read_stems(
    tool: ExternalTool,
    lead_backing: bool,
    out_dir: &Path,
    rate: u32,
    channels: u16,
    frames: usize,
) -> Result<Stems, StemError> {
    let mut files = Vec::new();
    collect_audio(out_dir, &mut files)?;
    let mut stems = Vec::new();
    for f in files {
        let mut name = stem_name(tool, &f);
        if lead_backing {
            name = lead_backing_name(&name)
                .ok_or_else(|| {
                    StemError::Model(format!(
                        "unexpected stem `{name}` from the tool (expected Vocals and Instrumental)"
                    ))
                })?
                .to_owned();
        }
        let bad = |why: &str| StemError::Model(format!("stem `{name}` from the tool: {why}"));
        let src = lento_decode::open(&f).map_err(|e| bad(&e.to_string()))?;
        let pcm = src.decode(|_| {}).map_err(|e| bad(&e.to_string()))?;
        if pcm.sample_rate() != rate || pcm.channels() != channels {
            return Err(bad(&format!(
                "{} Hz x{} differs from the input {rate} Hz x{channels}",
                pcm.sample_rate(),
                pcm.channels()
            )));
        }
        let mut samples = pcm.to_interleaved();
        let got = samples.len() / usize::from(channels);
        if got.abs_diff(frames) > MAX_LENGTH_SLACK {
            return Err(bad(&format!("length {got} frames, input has {frames}")));
        }
        samples.resize(frames * usize::from(channels), 0.0);
        stems.push(Stem {
            name: StemName::new(name),
            pcm: StemAudio {
                sample_rate: rate,
                channels,
                samples,
            },
        });
    }
    if stems.is_empty() {
        return Err(StemError::Model("the tool wrote no audio files".into()));
    }
    if lead_backing {
        for want in ["lead", "backing"] {
            if stems.iter().filter(|s| s.name.as_str() == want).count() != 1 {
                return Err(StemError::Model(format!(
                    "the tool did not write exactly one {want} stem"
                )));
            }
        }
    }
    stems.sort_by(|a, b| a.name.cmp(&b.name));
    Stems::new(stems)
}

impl StemSeparator for ExternalSeparator {
    fn model_id(&self) -> &str {
        &self.id
    }
    fn stem_names(&self) -> Vec<StemName> {
        Vec::new()
    }
    fn separate(
        &mut self,
        pcm: &Pcm,
        progress: &dyn Fn(f32),
        cancel: &AtomicBool,
    ) -> Result<Stems, StemError> {
        if !pcm.is_complete() {
            return Err(StemError::Model("input not fully decoded".into()));
        }
        if cancel.load(Ordering::Relaxed) {
            return Err(StemError::Cancelled);
        }
        let tmp = TempDir::new()?;
        let in_dir = tmp.0.join("in");
        let out_dir = tmp.0.join("out");
        std::fs::create_dir_all(&in_dir)?;
        std::fs::create_dir_all(&out_dir)?;
        let input = in_dir.join("song.wav");
        write_input(pcm, &input)?;

        let mut child = self.command(&input, &out_dir).spawn().map_err(|e| {
            StemError::Model(format!("cannot start {}: {e}", self.program.display()))
        })?;
        let Some(stderr) = child.stderr.take() else {
            kill(&mut child);
            return Err(StemError::Model("no stderr pipe".into()));
        };
        let rx = spawn_stderr_reader(stderr);

        let mut last = 0.0f32;
        let mut last_line = String::new();
        let mut last_report = Instant::now();
        progress(0.0);
        let status = loop {
            if cancel.load(Ordering::Relaxed) {
                kill(&mut child);
                return Err(StemError::Cancelled);
            }
            match rx.recv_timeout(TICK) {
                Ok(Msg::Percent(p)) => {
                    last = p.max(last);
                    progress(last * 0.99);
                    last_report = Instant::now();
                }
                Ok(Msg::Line(l)) => last_line = l,
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => {}
            }
            match child.try_wait() {
                Ok(Some(st)) => break st,
                Ok(None) => {}
                Err(e) => {
                    kill(&mut child);
                    return Err(e.into());
                }
            }
            if last_report.elapsed() >= REPORT_EVERY {
                progress(last * 0.99);
                last_report = Instant::now();
            }
        };
        // Pick up the tail of stderr (bounded: a grandchild may keep the pipe open).
        let deadline = Instant::now() + Duration::from_millis(200);
        while let Ok(m) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            if let Msg::Line(l) = m {
                last_line = l;
            }
        }
        if !status.success() {
            return Err(StemError::Model(format!(
                "{} failed ({status}): {}",
                self.tool.program_name(),
                last_line.trim()
            )));
        }
        let frames = pcm.to_interleaved().len() / usize::from(pcm.channels().max(1));
        let stems = read_stems(
            self.tool,
            self.lead_backing,
            &out_dir,
            pcm.sample_rate(),
            pcm.channels(),
            frames,
        )?;
        progress(1.0);
        Ok(stems)
    }
}
