// SPDX-License-Identifier: GPL-3.0-or-later
//! clap definitions: structure, global flags (SPEC-CLI-001/002) and the shared
//! processing flags (SPEC-CLI-004).

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};
use lento_types::Quality;

#[derive(Debug, Parser)]
#[command(
    name = "lento",
    version,
    about = "Practice audio: slow down, transpose and loop music"
)]
pub struct Cli {
    #[command(flatten)]
    pub global: Global,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Clone, Args)]
pub struct Global {
    /// More output (repeatable)
    #[arg(short, long, action = clap::ArgAction::Count, global = true)]
    pub verbose: u8,
    /// Less output (repeatable)
    #[arg(short, long, action = clap::ArgAction::Count, global = true)]
    pub quiet: u8,
    /// Machine-readable output on stdout
    #[arg(long, global = true)]
    pub json: bool,
    /// Config file to use instead of the default
    #[arg(long, value_name = "PATH", global = true)]
    pub config: Option<PathBuf>,
    /// Ignore and do not write the session
    #[arg(long, global = true)]
    pub no_session: bool,
    /// Use this session: a store key or a session file path
    #[arg(
        long,
        value_name = "KEY|PATH",
        global = true,
        conflicts_with = "no_session"
    )]
    pub session: Option<String>,
    /// Reuse the session of an earlier version of the file (it changed since)
    #[arg(long, global = true, conflicts_with = "no_session")]
    pub relink: bool,
    /// Stretch quality
    #[arg(long, value_enum, global = true)]
    pub quality: Option<QualityArg>,
    /// When to show progress bars
    #[arg(long, value_enum, default_value_t = Progress::Auto, global = true)]
    pub progress: Progress,
    /// Turn off colour (also: NO_COLOR)
    #[arg(long, global = true)]
    pub no_color: bool,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum QualityArg {
    Best,
    Fast,
}

impl From<QualityArg> for Quality {
    fn from(q: QualityArg) -> Self {
        match q {
            QualityArg::Best => Quality::Best,
            QualityArg::Fast => Quality::Fast,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum SnapArg {
    Beat,
    Bar,
    Off,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum Progress {
    Never,
    Auto,
    Always,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Show duration, format, tags and session status of files
    Info(InfoArgs),
    /// Show or change the stored session of a file
    #[command(subcommand)]
    Session(SessionCmd),
    /// Render a file with speed, pitch and loop settings applied
    #[command(visible_alias = "export")]
    Render(Box<RenderArgs>),
    /// Detect the tempo, downbeat and key of a file
    Analyze(AnalyzeArgs),
    /// Split a song into stems (vocals, drums, ...) or list its cached stems
    #[command(subcommand)]
    Stems(StemsCmd),
    /// Render many files with the same settings into one directory
    Batch(Box<BatchArgs>),
    /// Play a file in the terminal
    Play(Box<PlayArgs>),
}

#[derive(Debug, Args)]
pub struct PlayArgs {
    /// Audio file to play
    #[arg(value_name = "FILE", required_unless_present = "playlist")]
    pub input: Option<PathBuf>,
    /// Play the tracks of an .m3u/.m3u8 playlist in order (next/previous: Ctrl+N / Ctrl+P)
    #[arg(long, value_name = "FILE", conflicts_with_all = ["input", "session"])]
    pub playlist: Option<PathBuf>,
    /// Start here (a time: 83.5, 1:23, @name)
    #[arg(long, value_name = "T")]
    pub start: Option<String>,
    /// Open paused
    #[arg(long)]
    pub paused: bool,
    /// One status line instead of the full screen
    #[arg(long)]
    pub no_tui: bool,
    /// Output device
    #[arg(long, value_name = "NAME")]
    pub device: Option<String>,
    /// Start the speed trainer on open (needs a loop, e.g. `--loop @name`, or one from the session)
    #[arg(long)]
    pub trainer: bool,
    /// Trainer start speed in percent
    #[arg(long, value_name = "PCT")]
    pub trainer_start: Option<f64>,
    /// Trainer target speed in percent
    #[arg(long, value_name = "PCT")]
    pub trainer_target: Option<f64>,
    /// Trainer step in percentage points (0.1-50)
    #[arg(long, value_name = "POINTS")]
    pub trainer_step: Option<f64>,
    /// Trainer: passes per step (1-99)
    #[arg(long, value_name = "N")]
    pub trainer_every: Option<u32>,
    /// Seconds to go back when playback stops (0-60; saved with the song)
    #[arg(long, value_name = "SECONDS")]
    pub rewind_on_stop: Option<f64>,
    /// Silence before playback starts, in seconds (0-30)
    #[arg(long, value_name = "SECONDS")]
    pub start_delay: Option<f64>,
    #[command(flatten)]
    pub processing: Processing,
}

#[derive(Debug, Subcommand)]
pub enum SessionCmd {
    /// Print the stored session
    Show {
        #[arg(value_name = "FILE")]
        file: PathBuf,
    },
    /// Set values (creates the session if the file has none), e.g. speed=70% pitch=-2 loop=10-20 bpm=96 gap=1b
    Set {
        #[arg(value_name = "FILE")]
        file: PathBuf,
        /// Keys: speed, pitch, quality, bypass, loop (A-B, @name or none), pre-roll, gap,
        /// count-in, beats-per-loop, bpm, downbeat, beats-per-bar, snap (beat|bar|off)
        #[arg(required = true, value_name = "KEY=VALUE")]
        pairs: Vec<String>,
    },
    /// Print the song's named loops and markers as a JSON pack (to share them)
    Export {
        #[arg(value_name = "FILE")]
        file: PathBuf,
    },
    /// Add the loops and markers of a pack (a file, or - for stdin) to the song's session
    Import {
        #[arg(value_name = "FILE")]
        file: PathBuf,
        #[arg(value_name = "PACK")]
        pack: PathBuf,
    },
    /// Reset speed, pitch, volume, balance, channel mode and EQ (loops and markers stay); --all deletes the whole session
    Reset {
        #[arg(value_name = "FILE")]
        file: PathBuf,
        /// Delete the whole session after confirmation
        #[arg(long)]
        all: bool,
        /// Do not ask for confirmation
        #[arg(short = 'y', long)]
        yes: bool,
    },
    /// Edit the session as JSON in $VISUAL or $EDITOR; invalid JSON is refused
    Edit {
        #[arg(value_name = "FILE")]
        file: PathBuf,
    },
}

#[derive(Debug, Args)]
pub struct AnalyzeArgs {
    /// Audio file to analyse
    #[arg(value_name = "FILE")]
    pub file: PathBuf,
}

#[derive(Debug, Args)]
pub struct InfoArgs {
    /// Audio files to describe
    #[arg(required = true, value_name = "FILE")]
    pub files: Vec<PathBuf>,
}

/// Flags shared by `render` (and later `play`), SPEC-CLI-004.
#[derive(Debug, Clone, Args, Default)]
pub struct Processing {
    /// Playback speed, e.g. 70% or 0.7 (render, batch: a list 60,70,85 gives one output per speed)
    #[arg(short, long, value_name = "SPEED")]
    pub speed: Option<String>,
    /// Pitch shift, e.g. -2, +3st, -2st+15c, -35c
    #[arg(short, long, value_name = "PITCH", allow_hyphen_values = true)]
    pub pitch: Option<String>,
    /// Section to process, A-B (use .. between @names)
    #[arg(long, value_name = "A-B", conflicts_with_all = ["from", "to"])]
    pub range: Option<String>,
    /// Start time of the section
    #[arg(long, visible_alias = "ss", value_name = "T")]
    pub from: Option<String>,
    /// End time of the section
    #[arg(long, value_name = "T")]
    pub to: Option<String>,
    /// Loop A-B or @name
    #[arg(long = "loop", value_name = "A-B|@NAME")]
    pub loop_: Option<String>,
    /// Time played before the loop start: SECONDS, Nb (beats) or Nbar
    #[arg(long, value_name = "SECONDS|Nb|Nbar")]
    pub pre_roll: Option<String>,
    /// Silence between loop repeats: SECONDS, Nb (beats) or Nbar
    #[arg(long, value_name = "SECONDS|Nb|Nbar")]
    pub gap: Option<String>,
    /// Count-in beats before the loop
    #[arg(long, value_name = "BEATS")]
    pub count_in: Option<u32>,
    /// Loop length in beats, from a single --loop start (needs the tempo grid)
    #[arg(long, value_name = "N")]
    pub beats_per_loop: Option<u32>,
    /// Tempo of the song in beats per minute
    #[arg(long, value_name = "BPM")]
    pub bpm: Option<f64>,
    /// Time of the first beat of a bar
    #[arg(long, value_name = "T")]
    pub downbeat: Option<String>,
    /// Beats in a bar (1-16)
    #[arg(long, value_name = "N")]
    pub beats_per_bar: Option<u8>,
    /// Snap loops to the tempo grid
    #[arg(long, value_enum, value_name = "UNIT")]
    pub snap: Option<SnapArg>,
    /// Bypass all processing
    #[arg(long)]
    pub bypass: bool,
    /// Keep the voice's character while the pitch shifts (formant preservation; the default)
    #[arg(long, conflicts_with = "no_formant")]
    pub formant: bool,
    /// Turn formant preservation off
    #[arg(long)]
    pub no_formant: bool,
    /// Stop after N passes of the loop (play) or render N passes (same as --repeat)
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..=999))]
    pub loop_count: Option<u32>,
    /// EQ gains by frequency, to the nearest of the ten bands, e.g. "60:+3,1k:-2"
    #[arg(long, value_name = "FREQ:GAIN,...", allow_hyphen_values = true)]
    pub eq: Option<String>,
    /// EQ preset: a built-in key (flat, bass-boost, ...) or one from [eq.presets.NAME] of the config
    #[arg(long, value_name = "NAME")]
    pub eq_preset: Option<String>,
    /// EQ preamp in dB (-12 to 6)
    #[arg(long, value_name = "DB", allow_hyphen_values = true)]
    pub preamp: Option<f32>,
    /// Channel mode
    #[arg(long, value_enum, value_name = "MODE")]
    pub channel: Option<ChannelArg>,
    /// Balance, -100 (left) to 100 (right)
    #[arg(long, value_name = "N", allow_hyphen_values = true, value_parser = clap::value_parser!(i32).range(-100..=100))]
    pub balance: Option<i32>,
    /// Gain in dB
    #[arg(long, value_name = "DB", allow_hyphen_values = true)]
    pub gain: Option<f32>,
    /// Fade-in length in seconds, 0-30 (export only)
    #[arg(long, value_name = "T")]
    pub fade_in: Option<String>,
    /// Fade-out length in seconds, 0-30 (export only)
    #[arg(long, value_name = "T")]
    pub fade_out: Option<String>,
    /// Peak-normalise to DB dBFS (default -1) after the limiter (export only)
    #[arg(long, value_name = "DB", num_args = 0..=1, require_equals = true, default_missing_value = "-1", allow_hyphen_values = true)]
    pub normalize: Option<f32>,
    /// Bring the output to DB LUFS integrated loudness (default -16; export only; ignored with --normalize)
    #[arg(long, value_name = "DB", num_args = 0..=1, require_equals = true, default_missing_value = "-16", allow_hyphen_values = true)]
    pub loudness: Option<f32>,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum ChannelArg {
    Stereo,
    Left,
    Right,
    Mono,
    Swap,
    Invert,
}

#[derive(Debug, Clone, Default, Args)]
pub struct RenderArgs {
    /// Input file, or - for stdin
    #[arg(value_name = "INPUT")]
    pub input: PathBuf,
    /// Output file, or - for stdout
    #[arg(short, long, value_name = "PATH", required_unless_present = "dry_run")]
    pub output: Option<PathBuf>,
    /// Output format (default: from the output extension)
    #[arg(short = 't', long = "type", value_enum)]
    pub kind: Option<OutType>,
    /// Format of the input when it cannot be detected
    #[arg(long, value_name = "TYPE")]
    pub input_type: Option<String>,
    /// Sample format
    #[arg(long, value_parser = ["16", "24", "32f"])]
    pub bits: Option<String>,
    /// Output sample rate in Hz
    #[arg(long, value_name = "HZ")]
    pub rate: Option<u32>,
    /// Dither for 16-bit output
    #[arg(long, value_parser = ["tpdf", "none"])]
    pub dither: Option<String>,
    /// Overwrite an existing output
    #[arg(short = 'y', long)]
    pub overwrite: bool,
    /// Copy tags from the input or write none
    #[arg(long, value_enum)]
    pub tags: Option<Tags>,
    /// Write the effective settings to the session
    #[arg(long)]
    pub save: bool,
    /// Output name when -o is a directory or missing: {stem} {ext} {speed} {pitch} {marker} {loop} {n}
    #[arg(long, value_name = "TEMPLATE")]
    pub name_template: Option<String>,
    /// Print the effective settings and output name without rendering
    #[arg(long)]
    pub dry_run: bool,
    /// Passes of the --loop to render (1-999)
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..=999))]
    pub repeat: Option<u32>,
    /// Stretch in studied offline mode (sounds slightly different from playback)
    #[arg(long)]
    pub offline_stretch: bool,
    /// Bitrate in kbit/s: Opus (32-256) or MP3 (CBR: 128, 160, 192, 224, 256, 320), e.g. 128k
    #[arg(long, value_name = "RATE")]
    pub bitrate: Option<String>,
    /// Variable-bitrate quality: Ogg 0-10 (default 6), MP3 0-9 (0 best, default 2)
    #[arg(long, value_name = "N")]
    pub vbr_quality: Option<u8>,
    /// Render the speed trainer's ramp over the --loop (settings from the session or the --trainer-* flags)
    #[arg(long)]
    pub trainer: bool,
    /// Trainer start speed in percent
    #[arg(long, value_name = "PCT")]
    pub trainer_start: Option<f64>,
    /// Trainer target speed in percent
    #[arg(long, value_name = "PCT")]
    pub trainer_target: Option<f64>,
    /// Trainer step in percentage points (0.1-50)
    #[arg(long, value_name = "POINTS")]
    pub trainer_step: Option<f64>,
    /// Trainer: passes per step (1-99)
    #[arg(long, value_name = "N")]
    pub trainer_every: Option<u32>,
    /// Write one file per marker region of the session into the -o directory
    #[arg(long)]
    pub split_markers: bool,
    /// Render a mix of the cached stems: per-stem levels like "bass=off,drums=-6dB,vocals=solo"
    #[arg(long, value_name = "LEVELS")]
    pub stems: Option<String>,
    /// Backend whose cached stems --stems uses (default: the first one cached)
    #[arg(long, value_name = "BACKEND", requires = "stems")]
    pub stems_backend: Option<String>,
    /// Model of --stems-backend
    #[arg(long, value_name = "NAME", requires = "stems_backend")]
    pub stems_model: Option<String>,
    /// `{n}` of the name template (batch: the input's number, from 1)
    #[arg(skip)]
    pub name_index: usize,
    #[command(flatten)]
    pub processing: Processing,
}

/// `lento batch` (SPEC-CLI-020): the output flags of `render` for many inputs.
#[derive(Debug, Clone, Args)]
pub struct BatchArgs {
    /// Audio files, or quoted patterns like "songs/*.mp3" (`*` and `?` in the file name)
    #[arg(required = true, value_name = "INPUT")]
    pub inputs: Vec<String>,
    /// Directory for the outputs (created when missing)
    #[arg(long, value_name = "DIR", required = true)]
    pub out_dir: PathBuf,
    /// Files rendered at the same time (default: the number of CPU cores)
    #[arg(short, long, value_name = "N", value_parser = clap::value_parser!(u16).range(1..=256))]
    pub jobs: Option<u16>,
    /// Output format (default: wav)
    #[arg(short = 't', long = "type", value_enum)]
    pub kind: Option<OutType>,
    /// Sample format
    #[arg(long, value_parser = ["16", "24", "32f"])]
    pub bits: Option<String>,
    /// Dither for 16-bit output
    #[arg(long, value_parser = ["tpdf", "none"])]
    pub dither: Option<String>,
    /// Overwrite existing outputs
    #[arg(short = 'y', long)]
    pub overwrite: bool,
    /// Copy tags from the input or write none
    #[arg(long, value_enum)]
    pub tags: Option<Tags>,
    /// Output name: {stem} {ext} {speed} {pitch} {marker} {loop} {n} (default {stem}-{speed}.{ext})
    #[arg(long, value_name = "TEMPLATE")]
    pub name_template: Option<String>,
    /// Passes of the --loop to render (1-999)
    #[arg(long, value_name = "N", value_parser = clap::value_parser!(u32).range(1..=999))]
    pub repeat: Option<u32>,
    /// Stretch in studied offline mode
    #[arg(long)]
    pub offline_stretch: bool,
    /// Bitrate in kbit/s: Opus (32-256) or MP3 (CBR), e.g. 128k
    #[arg(long, value_name = "RATE")]
    pub bitrate: Option<String>,
    /// Variable-bitrate quality: Ogg 0-10, MP3 0-9
    #[arg(long, value_name = "N")]
    pub vbr_quality: Option<u8>,
    /// Render the speed trainer's ramp over the --loop
    #[arg(long)]
    pub trainer: bool,
    /// Trainer start speed in percent
    #[arg(long, value_name = "PCT")]
    pub trainer_start: Option<f64>,
    /// Trainer target speed in percent
    #[arg(long, value_name = "PCT")]
    pub trainer_target: Option<f64>,
    /// Trainer step in percentage points (0.1-50)
    #[arg(long, value_name = "POINTS")]
    pub trainer_step: Option<f64>,
    /// Trainer: passes per step (1-99)
    #[arg(long, value_name = "N")]
    pub trainer_every: Option<u32>,
    #[command(flatten)]
    pub processing: Processing,
}

impl From<&BatchArgs> for RenderArgs {
    /// The `render` flags of a batch; the caller sets `input`, `output` and `name_index`.
    fn from(b: &BatchArgs) -> Self {
        RenderArgs {
            kind: b.kind,
            bits: b.bits.clone(),
            dither: b.dither.clone(),
            overwrite: b.overwrite,
            tags: b.tags,
            name_template: b.name_template.clone(),
            repeat: b.repeat,
            offline_stretch: b.offline_stretch,
            bitrate: b.bitrate.clone(),
            vbr_quality: b.vbr_quality,
            trainer: b.trainer,
            trainer_start: b.trainer_start,
            trainer_target: b.trainer_target,
            trainer_step: b.trainer_step,
            trainer_every: b.trainer_every,
            processing: b.processing.clone(),
            ..RenderArgs::default()
        }
    }
}

/// `lento stems`: the separated parts of a song (SPEC-DSP-041).
#[derive(Debug, Subcommand)]
pub enum StemsCmd {
    /// Split a song into stems; the result is cached for `render --stems` and the players
    Split(StemsSplitArgs),
    /// Show the cached stems of a song
    List(StemsListArgs),
    /// Download the built-in stem model (once; needs the network)
    Download(StemsDownloadArgs),
    /// List the built-in stem models and whether they are downloaded
    Models,
}

#[derive(Debug, Args)]
pub struct StemsDownloadArgs {
    /// Model id (see `lento stems models`; default: htdemucs)
    #[arg(value_name = "MODEL")]
    pub model: Option<String>,
}

#[derive(Debug, Args)]
pub struct StemsSplitArgs {
    /// Audio file
    #[arg(value_name = "FILE")]
    pub file: PathBuf,
    /// Engine: builtin (default), demucs or audio-separator (the tool must be on PATH)
    #[arg(long, value_name = "BACKEND")]
    pub backend: Option<String>,
    /// Model name (builtin default: htdemucs)
    #[arg(long, value_name = "NAME")]
    pub model: Option<String>,
    /// Second pass: split this stem of the cached stems again (`vocals` into lead and backing).
    /// --model then names the profile (default: the RoFormer one; needs `audio-separator`) and
    /// --backend the cached split to start from (default: the first one cached)
    #[arg(long, value_name = "STEM")]
    pub stem: Option<String>,
    /// Split again even when the stems are cached
    #[arg(long)]
    pub force: bool,
}

#[derive(Debug, Args)]
pub struct StemsListArgs {
    /// Audio file
    #[arg(value_name = "FILE")]
    pub file: PathBuf,
    /// Also look for the stems of this backend
    #[arg(long, value_name = "BACKEND")]
    pub backend: Option<String>,
    /// Model of --backend
    #[arg(long, value_name = "NAME", requires = "backend")]
    pub model: Option<String>,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum OutType {
    Wav,
    Flac,
    Ogg,
    Opus,
    Mp3,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum Tags {
    Copy,
    None,
}
