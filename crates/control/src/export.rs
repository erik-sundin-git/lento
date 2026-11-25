// SPDX-License-Identifier: GPL-3.0-or-later
//! Export from the window (M4-18; SPEC-GUI-014 Export, SPEC-EXP-030 AC1, EXP-031, EXP-040).
//!
//! `Opts` is what the Export tab edits and turns, with the view, into render `Settings` and
//! an output name. `Running` runs `render::export` on its own thread with a cancel flag and a
//! progress channel, so the window never blocks. `batch` runs one set of settings over many
//! files (the playlist's "Batch export", `SPEC-EXP-030`).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use lento_engine::GapLen;
use lento_render::{
    DEFAULT_TEMPLATE, Dither, Effects, ExportJob, Format, LoopExport, NameFields, Progress,
    RenderError, Settings, Tags, expand_name,
};
use lento_types::{Pitch, Speed};

use crate::actions::View;
use crate::train::Gap;

/// The output formats the tab offers (MP3 only encodes with the `mp3` cargo feature).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fmt {
    Wav16,
    Wav24,
    Wav32f,
    Flac16,
    Flac24,
    Ogg,
    Opus,
    Mp3,
}

impl Fmt {
    pub const ALL: [Fmt; 8] = [
        Fmt::Wav16,
        Fmt::Wav24,
        Fmt::Wav32f,
        Fmt::Flac16,
        Fmt::Flac24,
        Fmt::Ogg,
        Fmt::Opus,
        Fmt::Mp3,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Fmt::Wav16 => "WAV 16-bit",
            Fmt::Wav24 => "WAV 24-bit",
            Fmt::Wav32f => "WAV 32-bit float",
            Fmt::Flac16 => "FLAC 16-bit",
            Fmt::Flac24 => "FLAC 24-bit",
            Fmt::Ogg => "Ogg Vorbis",
            Fmt::Opus => "Opus",
            Fmt::Mp3 => "MP3",
        }
    }
}

/// What to export (SPEC-GUI-014: song / range / loop x N).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Song,
    /// The A-B region once, as a plain range.
    Range,
    /// The loop played `passes` times, with the practice gap, count-in and pre-roll.
    Loop,
}

/// The Export tab's settings.
#[derive(Debug, Clone, PartialEq)]
pub struct Opts {
    pub fmt: Fmt,
    /// Ogg quality 0..=10 and Opus bitrate, kbit/s.
    pub ogg_quality: u8,
    pub opus_kbps: u16,
    /// MP3 VBR quality 0..=9 (lower is better).
    pub mp3_vbr: u8,
    pub scope: Scope,
    pub passes: u32,
    pub fade_in: f64,
    pub fade_out: f64,
    pub normalize: bool,
    pub normalize_dbfs: f32,
    pub template: String,
    /// Destination folder; `None`: next to the song.
    pub dir: Option<PathBuf>,
}

impl Default for Opts {
    fn default() -> Self {
        Self {
            fmt: Fmt::Wav16,
            ogg_quality: Format::DEFAULT_OGG_QUALITY,
            opus_kbps: Format::DEFAULT_OPUS_KBPS,
            mp3_vbr: 2,
            scope: Scope::Song,
            passes: 1,
            fade_in: 0.0,
            fade_out: 0.0,
            normalize: false,
            normalize_dbfs: lento_render::DEFAULT_NORMALIZE_DBFS,
            template: DEFAULT_TEMPLATE.into(),
            dir: None,
        }
    }
}

impl Opts {
    pub fn format(&self) -> Format {
        use lento_render::Mp3Mode;
        match self.fmt {
            Fmt::Wav16 => Format::Wav16,
            Fmt::Wav24 => Format::Wav24,
            Fmt::Wav32f => Format::Wav32f,
            Fmt::Flac16 => Format::Flac16,
            Fmt::Flac24 => Format::Flac24,
            Fmt::Ogg => Format::Ogg {
                quality: self.ogg_quality.min(10),
            },
            Fmt::Opus => Format::Opus {
                kbps: self.opus_kbps.clamp(32, 256),
            },
            Fmt::Mp3 => Format::Mp3(Mp3Mode::Vbr(self.mp3_vbr.min(9))),
        }
    }

    /// Render settings from these options and the view (speed, pitch, EQ, channel mode and
    /// balance as set in the window; volume is not exported, SPEC-EXP-004).
    pub fn settings(&self, v: &View) -> Result<Settings, String> {
        let eq = v.eq();
        let mut s = Settings {
            speed: v.speed,
            pitch: v.pitch,
            bypass: v.session.playback.bypass,
            limiter: v.aux.mix.limiter,
            effects: Effects {
                eq_bands: eq.bands,
                eq_preamp_db: eq.preamp_db,
                eq_bypass: eq.bypass,
                channel_mode: v.channel_mode(),
                balance: v.balance(),
                mono: v.aux.mix.mono,
                fade_in_secs: self.fade_in.clamp(0.0, lento_render::MAX_FADE_SECS),
                fade_out_secs: self.fade_out.clamp(0.0, lento_render::MAX_FADE_SECS),
                normalize_dbfs: self.normalize.then_some(self.normalize_dbfs.min(0.0)),
                ..Effects::default()
            },
            ..Settings::default()
        };
        match self.scope {
            Scope::Song => {}
            Scope::Range | Scope::Loop => {
                let r = v.region.ok_or("set a loop (A and B) first")?;
                if self.scope == Scope::Range {
                    s.range = Some((r.a(), Some(r.b())));
                } else {
                    s.loop_export = Some(self.loop_export(v, r));
                }
            }
        }
        Ok(s)
    }

    fn loop_export(&self, v: &View, r: lento_types::LoopRegion) -> LoopExport {
        let pr = &v.aux.pr;
        let mut x = LoopExport::new(r, self.passes.clamp(1, lento_render::MAX_PASSES));
        // The grid's beat wins; beats per loop is the fallback (SPEC-LOOP-012 AC2).
        x.beat_secs = v.aux.grid.map(|g| g.beat_len()).or_else(|| {
            let n = pr.beats_per_loop.filter(|&n| n > 0)?;
            Some(r.len_secs() / f64::from(n))
        });
        x.pre_roll = pr.pre_roll;
        x.count_in = pr.count_in.min(8);
        x.pre_roll_every_pass = pr.every_pass;
        x.count_in_every_pass = pr.every_pass;
        x.gap = match pr.gap {
            Gap::Secs(s) if s > 0.0 => Some(GapLen::Seconds(s)),
            Gap::Beats(b) if b > 0.0 => Some(GapLen::Beats(b)),
            _ => None,
        };
        x
    }

    /// The output file name for `song` (the template expanded, SPEC-EXP-031 AC1).
    pub fn file_name(&self, s: &Settings, song: &Path) -> Result<String, String> {
        let f = NameFields::for_settings(&stem(song), self.format().extension(), s, 1);
        expand_name(&self.template, &f).map_err(|e| e.to_string())
    }

    /// The full output path.
    pub fn target(&self, s: &Settings, song: &Path) -> Result<PathBuf, String> {
        let name = self.file_name(s, song)?;
        let dir = self
            .dir
            .clone()
            .or_else(|| song.parent().map(Path::to_path_buf))
            .unwrap_or_default();
        Ok(dir.join(name))
    }
}

fn stem(song: &Path) -> String {
    song.file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned())
}

/// The title the file will carry: `Title (75.0%, -2 st +15 c)` unless neutral (EXP-031).
pub fn title_preview(title: &str, speed: Speed, pitch: Pitch) -> String {
    let tags = Tags {
        title: Some(title.into()),
        artist: None,
        album: None,
        track: None,
    };
    tags.with_suffix(speed, pitch).title.unwrap_or_default()
}

/// One export to run.
#[derive(Debug, Clone)]
pub struct Request {
    pub song: PathBuf,
    pub out: PathBuf,
    pub settings: Settings,
    pub format: Format,
    /// The user confirmed replacing an existing file (EXP-031 AC2).
    pub overwrite: bool,
}

impl Request {
    /// Whether the target exists, so the window must ask first.
    pub fn needs_confirm(&self) -> bool {
        !self.overwrite && self.out.exists()
    }
}

/// What a running export reports.
#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    /// Fraction of the output, 0..=1.
    Progress(f64),
    Done(PathBuf),
    Cancelled,
    Failed(String),
}

/// An export on its own thread. Dropping it cancels and joins.
#[derive(Debug)]
pub struct Running {
    cancel: Arc<AtomicBool>,
    rx: Receiver<Update>,
    thread: Option<JoinHandle<()>>,
    finished: bool,
}

impl Running {
    pub fn start(req: Request) -> Running {
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, rx) = channel();
        let c = cancel.clone();
        let thread = std::thread::Builder::new()
            .name("export".into())
            .spawn(move || {
                let last = match run(&req, &c, Some(&tx)) {
                    Ok(p) => Update::Done(p),
                    Err(RenderError::Cancelled) => Update::Cancelled,
                    Err(e) => Update::Failed(e.to_string()),
                };
                let _ = tx.send(last);
            })
            .ok();
        Running {
            cancel,
            rx,
            thread,
            finished: false,
        }
    }

    /// Asks the export to stop; it does within 1 s and leaves no partial file (EXP-040 AC2).
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// Everything reported since the last call. After the final update `finished()` is true.
    pub fn poll(&mut self) -> Vec<Update> {
        let mut out = Vec::new();
        loop {
            match self.rx.try_recv() {
                Ok(u) => {
                    self.finished |= !matches!(u, Update::Progress(_));
                    out.push(u);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    if !self.finished {
                        self.finished = true;
                        out.push(Update::Failed("the export thread stopped".into()));
                    }
                    break;
                }
            }
        }
        out
    }

    pub fn finished(&self) -> bool {
        self.finished
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.cancel();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn other(e: impl std::fmt::Display) -> RenderError {
    RenderError::Io(std::io::Error::other(e.to_string()))
}

/// Decodes `req.song` (watching the cancel flag), then exports.
fn run(
    req: &Request,
    cancel: &AtomicBool,
    tx: Option<&Sender<Update>>,
) -> Result<PathBuf, RenderError> {
    let src = lento_decode::open(&req.song).map_err(other)?;
    let info = src.info().clone();
    let job = src.spawn(|_| {});
    while !job.is_finished() {
        if cancel.load(Ordering::Relaxed) {
            job.cancel();
            return Err(RenderError::Cancelled);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let pcm = job.join().map_err(other)?;
    let export = ExportJob {
        pcm: &pcm,
        input_path: Some(&req.song),
        output: &req.out,
        settings: req.settings,
        format: req.format,
        dither: Dither::Tpdf,
        tags: Some(Tags::from_song(&info)),
        overwrite: req.overwrite,
    };
    let mut last = Instant::now() - Duration::from_secs(1);
    let done = lento_render::export(&export, cancel, &mut |p: Progress| {
        // About ten updates a second are plenty (EXP-040 AC1: at least one a second).
        if let Some(tx) = tx
            && last.elapsed() >= Duration::from_millis(100)
        {
            last = Instant::now();
            let _ = tx.send(Update::Progress(p.fraction()));
        }
    })?;
    Ok(done.path)
}

/// How one file of a batch ended.
#[derive(Debug, Clone, PartialEq)]
pub enum BatchResult {
    Done(PathBuf),
    Failed(String),
    /// The batch was cancelled before or during this file.
    Cancelled,
}

/// What `batch` writes and how.
#[derive(Debug, Clone)]
pub struct BatchJob<'a> {
    pub inputs: &'a [PathBuf],
    pub dir: &'a Path,
    pub opts: &'a Opts,
    pub settings: Settings,
    /// Files at once (SPEC-EXP-030 AC2).
    pub jobs: usize,
    pub overwrite: bool,
}

/// Exports every input with the same settings into `job.dir` (SPEC-EXP-030 AC1-AC3): up to
/// `jobs` files at once, a failing file never stops the others, `cancel` stops the rest. Loop
/// and range settings are ignored (each song is exported whole). `on_done(i, result)` is
/// called as each file finishes. Names come from `opts.template`, `{n}` the 1-based index.
pub fn batch(
    job: &BatchJob,
    cancel: &AtomicBool,
    on_done: &(dyn Fn(usize, &BatchResult) + Sync),
) -> Vec<BatchResult> {
    let mut s = job.settings;
    s.range = None;
    s.loop_export = None;
    let results: Vec<Mutex<BatchResult>> = job
        .inputs
        .iter()
        .map(|_| Mutex::new(BatchResult::Cancelled))
        .collect();
    let next = AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for _ in 0..job.jobs.clamp(1, job.inputs.len().max(1)) {
            sc.spawn(|| {
                while !cancel.load(Ordering::Relaxed) {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(song) = job.inputs.get(i) else { break };
                    let r = one(job, song, s, i + 1, cancel);
                    on_done(i, &r);
                    *results[i].lock().unwrap_or_else(|e| e.into_inner()) = r;
                }
            });
        }
    });
    results
        .into_iter()
        .map(|m| m.into_inner().unwrap_or_else(|e| e.into_inner()))
        .collect()
}

fn one(job: &BatchJob, song: &Path, s: Settings, n: usize, cancel: &AtomicBool) -> BatchResult {
    let format = job.opts.format();
    let fields = NameFields::for_settings(&stem(song), format.extension(), &s, n);
    let out = match expand_name(&job.opts.template, &fields) {
        Ok(name) => job.dir.join(name),
        Err(e) => return BatchResult::Failed(e.to_string()),
    };
    let req = Request {
        song: song.to_path_buf(),
        out,
        settings: s,
        format,
        overwrite: job.overwrite,
    };
    // A panic in one file is that file's failure (SPEC-EXP-030 AC3).
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&req, cancel, None)));
    match r {
        Ok(Ok(p)) => BatchResult::Done(p),
        Ok(Err(RenderError::Cancelled)) => BatchResult::Cancelled,
        Ok(Err(e)) => BatchResult::Failed(e.to_string()),
        Err(_) => BatchResult::Failed("internal error".into()),
    }
}

#[cfg(test)]
#[path = "export_tests.rs"]
mod tests;
