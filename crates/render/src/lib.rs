// SPDX-License-Identifier: GPL-3.0-or-later
//! Offline render/export using the live DSP chain (SPEC-EXP-001/002/003/010/012/020/031/040).
//!
//! [`render`] runs `dsp::Chain` faster than real time over a decoded song and returns exactly
//! `round(len / speed)` interleaved frames. [`export`] adds the file side: format, dither,
//! tags, temporary file + rename, overwrite rules, progress and cancel.

pub mod background;
mod driver;
mod effects;
mod flac;
mod looping;
#[cfg(feature = "mp3")]
mod mp3;
mod naming;
mod ogg;
mod opus;
mod quant;
mod resample;
mod split;
mod stems;
mod tags;
mod wav;

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use lento_decode::Pcm;
use lento_types::{Pitch, Quality, Speed, Time};

pub use effects::{
    BAND_RANGE_DB, ChannelMode, DEFAULT_NORMALIZE_DBFS, EQ_BANDS, Effects, MAX_FADE_SECS,
    PREAMP_RANGE_DB,
};
pub use lento_types::StemLevel;
pub use looping::{LoopExport, MAX_PASSES, TrainerExport};
pub use naming::{DEFAULT_TEMPLATE, NameFields, expand_name};
pub use quant::{DITHER_SEED, Dither};
pub use split::{
    LEAD_LABEL, MIN_LEAD_SECS, Marker, SplitOutput, SplitRegion, export_split, split_names,
    split_regions,
};
pub use lento_dsp::StemPcm;
pub use stems::mix_stems;
pub use tags::Tags;

/// Whether MP3 export is compiled in (the `mp3` cargo feature).
pub const MP3_AVAILABLE: bool = cfg!(feature = "mp3");

/// Fade at both ends of a range export (SPEC-EXP-020 AC3).
pub const RANGE_FADE_MS: f64 = 5.0;

#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("cancelled")]
    Cancelled,
    #[error("the range is empty")]
    EmptyRange,
    #[error("decoding stopped before the end of the range")]
    SourceStopped,
    #[error("processing failed: {0}")]
    Engine(&'static str),
    #[error("unknown output format for {0:?}; give the format explicitly")]
    UnknownFormat(PathBuf),
    #[error("{0:?} exists; pass overwrite to replace it")]
    Exists(PathBuf),
    #[error("the output path is the input path: {0:?}")]
    SameAsInput(PathBuf),
    #[error("bad name template: {0}")]
    Template(String),
    #[error("encoding failed: {0}")]
    Encode(String),
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

/// Settings fixed for the whole render.
#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub speed: Speed,
    pub pitch: Pitch,
    pub quality: Quality,
    pub bypass: bool,
    pub limiter: bool,
    /// Source-time range `[from, to]`; `to == None` runs to the song end. `None` = whole song.
    pub range: Option<(Time, Option<Time>)>,
    /// Use Rubber Band's studied offline mode instead of the real-time mode live playback
    /// uses. Opt-in: it sounds slightly different from playback (ADR 0001 §5).
    pub offline_stretch: bool,
    /// Render a loop (N passes) with pre-roll, gap and count-in instead of `range`.
    pub loop_export: Option<LoopExport>,
    /// EQ, channel mode, balance, gain, fades and normalisation (SPEC-EXP-003/004/022).
    pub effects: Effects,
    /// Output sample rate in Hz; `None` keeps the source rate (SPEC-EXP-003 AC4).
    pub out_rate: Option<u32>,
}

impl Settings {
    /// Speed actually applied: bypass plays the original at 100 %.
    pub fn effective_speed(&self) -> Speed {
        if self.bypass {
            Speed::NORMAL
        } else {
            self.speed
        }
    }

    /// Pitch actually applied (0 under bypass).
    pub fn effective_pitch(&self) -> Pitch {
        if self.bypass { Pitch::ZERO } else { self.pitch }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            speed: Speed::NORMAL,
            pitch: Pitch::ZERO,
            quality: Quality::Best,
            bypass: false,
            limiter: true,
            range: None,
            offline_stretch: false,
            loop_export: None,
            effects: Effects::default(),
            out_rate: None,
        }
    }
}

/// Progress in output frames; reported every few thousand frames (well under 1 s apart).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Progress {
    pub done: u64,
    pub total: u64,
}

impl Progress {
    pub fn fraction(&self) -> f64 {
        if self.total == 0 {
            1.0
        } else {
            (self.done as f64 / self.total as f64).min(1.0)
        }
    }
}

/// Rendered audio: interleaved f32 at the source rate and channel count.
#[derive(Debug)]
pub struct Rendered {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub channels: u16,
}

impl Rendered {
    pub fn frames(&self) -> usize {
        self.samples.len() / self.channels.max(1) as usize
    }
}

/// Render `pcm` through the chain. Blocks while the decode is still running. Checks `cancel`
/// every few thousand frames.
pub fn render(
    pcm: &Pcm,
    settings: &Settings,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Result<Rendered, RenderError> {
    driver::render(pcm, settings, cancel, progress)
}

/// MP3 rate control (SPEC-EXP-011 AC3). Only encodable with the `mp3` feature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mp3Mode {
    /// VBR quality 0 (best) to 9; default 2.
    Vbr(u8),
    /// CBR kbit/s: 128, 160, 192, 224, 256 or 320.
    Cbr(u16),
}

/// Output file format (SPEC-EXP-010). Default depth is 16-bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Wav16,
    Wav24,
    Wav32f,
    Flac16,
    Flac24,
    /// Ogg Vorbis, VBR quality 0..=10 (SPEC-EXP-011 AC1).
    Ogg {
        quality: u8,
    },
    /// Opus in Ogg, 32..=256 kbit/s, always 48 kHz (SPEC-EXP-011 AC2).
    Opus {
        kbps: u16,
    },
    /// MP3 through LAME, behind the `mp3` feature (SPEC-EXP-011 AC3).
    Mp3(Mp3Mode),
}

impl Format {
    pub const DEFAULT_OGG_QUALITY: u8 = 6;
    pub const DEFAULT_OPUS_KBPS: u16 = 128;

    /// Default format for an extension (`wav`, `flac`, `ogg`, `opus`, any case): 16-bit
    /// WAV/FLAC, Vorbis quality 6, Opus 128 kbit/s. Other extensions are an error.
    pub fn from_path(path: &Path) -> Result<Format, RenderError> {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        match ext.as_deref() {
            Some("wav") => Ok(Format::Wav16),
            Some("flac") => Ok(Format::Flac16),
            Some("ogg") => Ok(Format::Ogg {
                quality: Format::DEFAULT_OGG_QUALITY,
            }),
            Some("opus") => Ok(Format::Opus {
                kbps: Format::DEFAULT_OPUS_KBPS,
            }),
            #[cfg(feature = "mp3")]
            Some("mp3") => Ok(Format::Mp3(Mp3Mode::Vbr(2))),
            #[cfg(not(feature = "mp3"))]
            Some("mp3") => Err(RenderError::Encode(
                "MP3 export needs the `mp3` cargo feature (build with --features mp3)".into(),
            )),
            _ => Err(RenderError::UnknownFormat(path.to_path_buf())),
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Format::Wav16 | Format::Wav24 | Format::Wav32f => "wav",
            Format::Flac16 | Format::Flac24 => "flac",
            Format::Ogg { .. } => "ogg",
            Format::Opus { .. } => "opus",
            Format::Mp3(_) => "mp3",
        }
    }

    /// Integer bit depth, or `None` for 32-bit float.
    pub fn int_bits(self) -> Option<u32> {
        match self {
            Format::Wav16 | Format::Flac16 => Some(16),
            Format::Wav24 | Format::Flac24 => Some(24),
            Format::Wav32f | Format::Ogg { .. } | Format::Opus { .. } | Format::Mp3(_) => None,
        }
    }
}

/// One export.
#[derive(Debug)]
pub struct ExportJob<'a> {
    pub pcm: &'a Pcm,
    /// Source file path, used to refuse writing over it (SPEC-EXP-031 AC3).
    pub input_path: Option<&'a Path>,
    pub output: &'a Path,
    pub settings: Settings,
    pub format: Format,
    pub dither: Dither,
    /// Tags to write (the speed/pitch title suffix is added here); `None` = no tags.
    pub tags: Option<Tags>,
    /// Replace an existing output (`-y`). Otherwise [`RenderError::Exists`].
    pub overwrite: bool,
}

/// Result of a finished export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exported {
    pub frames: u64,
    pub path: PathBuf,
}

/// Render and write `job.output`. The file is written to a temporary name next to it and
/// renamed when complete; failure or cancel leaves nothing behind (SPEC-EXP-031 AC4).
pub fn export(
    job: &ExportJob,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Result<Exported, RenderError> {
    check_paths(job)?;
    let mut r = render(job.pcm, &job.settings, cancel, progress)?;
    if let Some(to) = job
        .settings
        .out_rate
        .filter(|&t| t > 0 && t != r.sample_rate)
    {
        let ch = usize::from(r.channels.max(1));
        r.samples = resample::resample(&r.samples, ch, r.sample_rate, to);
        r.sample_rate = to;
    }
    let tags = job.tags.as_ref().map(|t| {
        t.with_suffix(
            job.settings.effective_speed(),
            job.settings.effective_pitch(),
        )
    });
    let tmp = temp_path(job.output);
    let written = match job.format {
        Format::Flac16 | Format::Flac24 => {
            flac::write(&tmp, &r, job.format, job.dither, tags.as_ref())
        }
        Format::Ogg { quality } => ogg::write(&tmp, &r, quality, tags.as_ref(), cancel),
        Format::Opus { kbps } => opus::write(&tmp, &r, kbps, tags.as_ref(), cancel),
        #[cfg(feature = "mp3")]
        Format::Mp3(mode) => mp3::write(&tmp, &r, mode, tags.as_ref(), cancel),
        #[cfg(not(feature = "mp3"))]
        Format::Mp3(_) => Err(RenderError::Encode(
            "MP3 export needs the `mp3` cargo feature (build with --features mp3)".into(),
        )),
        _ => wav::write(&tmp, &r, job.format, job.dither, tags.as_ref()),
    };
    let result = written.and_then(|()| publish(&tmp, job.output, job.overwrite));
    if let Err(e) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    Ok(Exported {
        frames: r.frames() as u64,
        path: job.output.to_path_buf(),
    })
}

/// Move the finished temp file into place. Without `overwrite`, `hard_link` fails if the
/// destination exists, so a file created since the early check is never clobbered.
fn publish(tmp: &Path, dest: &Path, overwrite: bool) -> Result<(), RenderError> {
    if overwrite {
        return std::fs::rename(tmp, dest).map_err(Into::into);
    }
    match std::fs::hard_link(tmp, dest) {
        Ok(()) => {
            std::fs::remove_file(tmp)?;
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            Err(RenderError::Exists(dest.to_path_buf()))
        }
        // Filesystems without hard links (FAT/exFAT, some network mounts): fall back to
        // check-then-rename, which only has the small race the hard link avoided.
        Err(_) if dest.exists() => Err(RenderError::Exists(dest.to_path_buf())),
        Err(_) => std::fs::rename(tmp, dest).map_err(Into::into),
    }
}

fn check_paths(job: &ExportJob) -> Result<(), RenderError> {
    if let Some(input) = job.input_path
        && same_file(input, job.output)
    {
        return Err(RenderError::SameAsInput(job.output.to_path_buf()));
    }
    if !job.overwrite && job.output.exists() {
        return Err(RenderError::Exists(job.output.to_path_buf()));
    }
    Ok(())
}

fn same_file(a: &Path, b: &Path) -> bool {
    let canon = |p: &Path| {
        let name = p.file_name()?;
        let dir = p
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        Some(dir.canonicalize().ok()?.join(name))
    };
    match (canon(a), canon(b)) {
        (Some(a), Some(b)) => a == b,
        _ => a == b,
    }
}

fn temp_path(out: &Path) -> PathBuf {
    let name = out
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    out.with_file_name(format!(".{name}.part"))
}
