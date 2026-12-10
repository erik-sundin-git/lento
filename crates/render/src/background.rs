// SPDX-License-Identifier: GPL-3.0-or-later
//! Background export for the windows (M4-18; SPEC-GUI-014 Export, SPEC-EXP-030 AC1,
//! SPEC-EXP-040).
//!
//! `Running` decodes and runs [`export`] on its own thread with a cancel flag and a progress
//! channel, so a window never blocks. [`batch`] runs one set of settings over many files
//! (the playlist's "Batch export").

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::stems::mix_stems_cancellable;
use crate::{
    Dither, ExportJob, Format, NameFields, Progress, RenderError, Settings, StemLevel, StemPcm,
    Tags, expand_name, export,
};

/// One export to run.
#[derive(Debug, Clone)]
pub struct Request {
    pub song: PathBuf,
    pub out: PathBuf,
    pub settings: Settings,
    pub format: Format,
    /// The user confirmed replacing an existing file (EXP-031 AC2).
    pub overwrite: bool,
    /// Render from these shared 16-bit stems at these levels instead of decoding `song`
    /// (M5-09b; SPEC-DSP-041 AC6). The job mixes them on its own thread with [`mix_stems`];
    /// `song` still names the input (same-file check) and supplies the tags.
    pub stems: Option<(StemPcm, Vec<StemLevel>)>,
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
    /// Decoding the song: the fraction when the container reports a length (sent at least
    /// once a second, and once at the start; EXP-040 AC1).
    Decoding(Option<f64>),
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
                lower_priority();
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
                    self.finished |= !matches!(u, Update::Progress(_) | Update::Decoding(_));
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

/// The nice value of export threads: below playback, so an export never takes CPU time
/// the engine's render-ahead thread needs (SPEC-EXP-040 AC3). Sharing a core, a nice-0
/// thread gets 3x the time (CFS weights 1024:335); at 10 (about 9x) an export on a fully
/// loaded 4-core machine crawled.
const EXPORT_NICE: i32 = 5;

/// Lowers the calling thread's scheduling priority to [`EXPORT_NICE`]. On Linux the nice
/// value is per thread and inherited by threads it starts, so the decode helper
/// (`Source::spawn`) and the encoder run lower too. Elsewhere a no-op (macOS would change the
/// whole process). Best effort: a failure leaves the priority as it was.
fn lower_priority() {
    #[cfg(target_os = "linux")]
    {
        // Straight from the C library std already links (as `apps/cli/src/signal.rs`).
        unsafe extern "C" {
            fn getpriority(which: i32, who: u32) -> i32;
            fn setpriority(which: i32, who: u32, prio: i32) -> i32;
        }
        const PRIO_PROCESS: i32 = 0;
        // SAFETY: plain values, no pointers. On Linux `who = 0` with PRIO_PROCESS is the
        // calling thread only (setpriority(2), NOTES).
        let now = unsafe { getpriority(PRIO_PROCESS, 0) };
        // The nice value is absolute: never move a thread that already runs lower (e.g. the
        // GUI started under `nice -n 10`) back up, which a privileged process could do. An
        // error reads as -1, which is below EXPORT_NICE, so it still lowers.
        if now < EXPORT_NICE {
            // SAFETY: as above.
            let _ = unsafe { setpriority(PRIO_PROCESS, 0, EXPORT_NICE) };
        }
    }
}

fn other(e: impl std::fmt::Display) -> RenderError {
    RenderError::Io(std::io::Error::other(e.to_string()))
}

/// Decodes `req.song` (watching the cancel flag), then exports. With `req.stems` the audio
/// is the stem mix instead and the song is only opened for its tags (headers, no decode).
fn run(
    req: &Request,
    cancel: &AtomicBool,
    tx: Option<&Sender<Update>>,
) -> Result<PathBuf, RenderError> {
    if let Some((stems, levels)) = &req.stems {
        let tags = lento_decode::open(&req.song)
            .ok()
            .map(|s| Tags::from_song(s.info()));
        if cancel.load(Ordering::Relaxed) {
            return Err(RenderError::Cancelled);
        }
        if let Some(tx) = tx {
            let _ = tx.send(Update::Decoding(None));
        }
        let pcm = mix_stems_cancellable(stems, levels, cancel)?;
        return run_export(req, &pcm, tags, cancel, tx);
    }
    let src = lento_decode::open(&req.song).map_err(other)?;
    let info = src.info().clone();
    let (frames, total) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicU64::new(0)));
    let (f2, t2) = (frames.clone(), total.clone());
    let job = src.spawn(move |p| {
        f2.store(p.frames, Ordering::Relaxed);
        t2.store(p.total.unwrap_or(0), Ordering::Relaxed);
    });
    let say = |tx: Option<&Sender<Update>>| {
        let t = total.load(Ordering::Relaxed);
        let f = (t > 0).then(|| (frames.load(Ordering::Relaxed) as f64 / t as f64).min(1.0));
        if let Some(tx) = tx {
            let _ = tx.send(Update::Decoding(f));
        }
    };
    say(tx);
    let mut last = Instant::now();
    while !job.is_finished() {
        if cancel.load(Ordering::Relaxed) {
            // Dropping the job joins the decode thread.
            job.cancel();
            drop(job);
            return Err(RenderError::Cancelled);
        }
        if last.elapsed() >= Duration::from_millis(250) {
            last = Instant::now();
            say(tx);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let pcm = job.join().map_err(other)?;
    run_export(req, &pcm, Some(Tags::from_song(&info)), cancel, tx)
}

fn run_export(
    req: &Request,
    pcm: &lento_decode::Pcm,
    tags: Option<Tags>,
    cancel: &AtomicBool,
    tx: Option<&Sender<Update>>,
) -> Result<PathBuf, RenderError> {
    let job_spec = ExportJob {
        pcm,
        input_path: Some(&req.song),
        output: &req.out,
        settings: req.settings,
        format: req.format,
        dither: Dither::Tpdf,
        tags,
        overwrite: req.overwrite,
    };
    let mut last = Instant::now() - Duration::from_secs(1);
    let done = export(&job_spec, cancel, &mut |p: Progress| {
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
    pub format: Format,
    /// The name template (SPEC-EXP-031); `{n}` is the 1-based index.
    pub template: &'a str,
    pub settings: Settings,
    /// One `Settings` per input (e.g. each song's own session, SPEC-EXP-030 AC4); empty
    /// means `settings` for all. Range and loop are ignored as for `settings`.
    pub per_input: &'a [Settings],
    /// Files at once (SPEC-EXP-030 AC2).
    pub jobs: usize,
    pub overwrite: bool,
}

/// Exports every input with the same settings into `job.dir` (SPEC-EXP-030 AC1-AC3): up to
/// `jobs` files at once, a failing file never stops the others, `cancel` stops the rest. Loop
/// and range settings are ignored (each song is exported whole). `on_done(i, result)` is
/// called as each file finishes. Names come from `template`, `{n}` the 1-based index.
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
                lower_priority();
                while !cancel.load(Ordering::Relaxed) {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    let Some(song) = job.inputs.get(i) else { break };
                    let mut si = job.per_input.get(i).copied().unwrap_or(s);
                    si.range = None;
                    si.loop_export = None;
                    let r = one(job, song, si, i + 1, cancel);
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
    let format = job.format;
    let fields = NameFields::for_settings(&stem(song), format.extension(), &s, n);
    let out = match expand_name(job.template, &fields) {
        Ok(name) => job.dir.join(name),
        Err(e) => return BatchResult::Failed(e.to_string()),
    };
    let req = Request {
        song: song.to_path_buf(),
        out,
        settings: s,
        format,
        overwrite: job.overwrite,
        stems: None,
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

fn stem(song: &Path) -> String {
    song.file_stem()
        .map_or_else(String::new, |s| s.to_string_lossy().into_owned())
}

#[cfg(test)]
#[path = "background_tests.rs"]
mod tests;
