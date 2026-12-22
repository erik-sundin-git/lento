// SPDX-License-Identifier: GPL-3.0-or-later
//! The one `worker` thread for slow jobs (song open with its session lookup, song analysis,
//! any other blocking call), so the GUI thread never does file I/O or waits on a job. Results
//! go back through the `deliver` callback: in the app that is `CxxQtThread::queue`, in tests a
//! channel.
//!
//! The analysis itself runs on its own `analysis` thread; the worker polls it between jobs, so
//! other jobs (an open, a call) do not wait for it or cancel it. A newer `Analyse` supersedes
//! it, and [`Job::StopAnalysis`] (sent when the engine has loaded another song) stops it; an
//! open alone does not, because the engine may still fail to load that song. A panicking job becomes a [`Done::Failed`] (or the open's
//! error) and the worker keeps going. Dropping the [`Worker`] cancels: the running analysis
//! stops, queued jobs are dropped and nothing is delivered after the drop returns.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use lento_control::View;
use lento_control::analysis::{self, Opened as Analysed};
use lento_control::session::{Opened, SessionCtx, open_song};
use lento_engine::{Command, Pcm};
use lento_render::background::{Request, Running as ExportRun, Update};
use lento_session::Store;

/// Q20: a song's session target, shared by the worker (saves) and the GUI thread (the last save).
pub type SharedCtx = Arc<Shared>;

/// Q20: the target and the order of its writes. A snapshot gets a number when it is taken
/// ([`Shared::stamp`]); a write of a snapshot older than the last one written is skipped, so a
/// queued autosave can never land after the final save.
#[derive(Debug)]
pub struct Shared {
    /// The target and the number of the newest snapshot written.
    inner: std::sync::Mutex<(SessionCtx, u64)>,
    next: std::sync::atomic::AtomicU64,
}

impl Shared {
    pub fn new(ctx: SessionCtx) -> Self {
        Self {
            inner: std::sync::Mutex::new((ctx, 0)),
            next: std::sync::atomic::AtomicU64::new(1),
        }
    }

    /// The number for a snapshot taken now.
    pub fn stamp(&self) -> u64 {
        self.next.fetch_add(1, Ordering::SeqCst)
    }
}

/// Q20: writes snapshot `seq` of the session through `ctx` and clears what that write consumed
/// (the relink and the set-aside of a corrupt file). A snapshot older than the last one
/// written is skipped (`Ok`).
pub fn write_session(
    ctx: &SharedCtx,
    seq: u64,
    session: &lento_session::Session,
) -> Result<(), String> {
    let mut g = ctx
        .inner
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if seq < g.1 {
        return Ok(());
    }
    let (c, last) = &mut *g;
    c.save(session)?;
    (c.relink, c.corrupt, c.existed) = (None, false, true);
    *last = seq;
    Ok(())
}

/// A slow job.
pub enum Job {
    /// Probe `path` and look up its session (`store` of `None`: no session).
    Open {
        path: PathBuf,
        store: Option<Store>,
    },
    /// Analyse song number `song` (the engine's snapshot counter) at `path` into `cache`.
    Analyse {
        song: u64,
        path: PathBuf,
        pcm: Pcm,
        cache: PathBuf,
    },
    /// Stop the running analysis, if any (another song is loaded).
    StopAnalysis,
    // Q11: an export on its own thread (`render::background`); the worker polls it between
    // jobs and delivers `Done::Export` updates. Cancel with `CancelExport`; dropping the
    // worker cancels it too.
    Export(Box<Request>),
    CancelExport,
    // Q10: one stems request on its own thread (`stems::Run`); the worker polls it like the
    // export and delivers `Done::Stems`. A new request or `CancelStems` ends the old one.
    Stems(Box<crate::stems::Request>),
    CancelStems,
    // Q20: write the session (file I/O). `ctx` is shared with the GUI thread, which writes it
    // itself on quit (`SharedCtx`).
    Save {
        ctx: SharedCtx,
        seq: u64,
        /// The engine's song counter when the snapshot was taken.
        song: u64,
        session: Box<lento_session::Session>,
        manual: bool,
    },
    /// Any other blocking call; `what` names it in the error if it panics.
    Call {
        what: String,
        f: Box<dyn FnOnce() -> Option<Done> + Send>,
    },
}

impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Job::Open { path, .. } => f.debug_struct("Open").field("path", path).finish(),
            Job::Analyse { song, path, .. } => f
                .debug_struct("Analyse")
                .field("song", song)
                .field("path", path)
                .finish(),
            Job::StopAnalysis => f.write_str("StopAnalysis"),
            Job::Export(r) => f.debug_struct("Export").field("out", &r.out).finish(),
            Job::CancelExport => f.write_str("CancelExport"),
            Job::Stems(r) => f.debug_struct("Stems").field("kind", &r.kind).finish(),
            Job::CancelStems => f.write_str("CancelStems"),
            Job::Save { manual, .. } => f.debug_struct("Save").field("manual", manual).finish(),
            Job::Call { what, .. } => f.debug_struct("Call").field("what", what).finish(),
        }
    }
}

/// Applies an analysis to the view on the GUI thread; the command to send, if any.
pub type ApplyAnalysis = Box<dyn FnOnce(&mut View) -> Option<Command> + Send>;

/// A finished job.
pub enum Done {
    /// `Ok(None)`: the song opens without a session.
    Opened {
        path: PathBuf,
        result: Result<Option<Box<SessionCtx>>, String>,
    },
    /// Q20: a save finished.
    Saved {
        manual: bool,
        song: u64,
        result: Result<(), String>,
    },
    Analysed {
        song: u64,
        /// Q10: the detected key (tonic 0 = C, minor).
        key: Option<(u8, bool)>,
        apply: ApplyAnalysis,
    },
    /// The file changed since an older session was saved: ask "Is this the same song?"
    /// (`yes` reuses the old session, `no` starts a fresh one).
    Relink {
        path: PathBuf,
        yes: Box<SessionCtx>,
        no: Box<SessionCtx>,
    },
    /// Q11: progress and the outcome of the export.
    Export(Update),
    /// Q10: an update of the stems job for song number `.0`.
    Stems(u64, u64, crate::stems::Update),
    /// A job failed without a result of its own (a panic, a failed analysis): show the text.
    Failed(String),
}

impl std::fmt::Debug for Done {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Done::Opened { path, result } => f
                .debug_struct("Opened")
                .field("path", path)
                .field("ok", &result.is_ok())
                .finish(),
            Done::Analysed { song, .. } => f.debug_struct("Analysed").field("song", song).finish(),
            Done::Relink { path, .. } => f.debug_struct("Relink").field("path", path).finish(),
            Done::Saved { manual, result, .. } => f
                .debug_struct("Saved")
                .field("manual", manual)
                .field("ok", &result.is_ok())
                .finish(),
            Done::Failed(e) => f.debug_tuple("Failed").field(e).finish(),
            Done::Export(u) => f.debug_tuple("Export").field(u).finish(),
            Done::Stems(s, r, u) => f.debug_tuple("Stems").field(s).field(r).field(u).finish(),
        }
    }
}

/// The worker thread and its queue.
#[derive(Debug)]
pub struct Worker {
    tx: Option<Sender<Job>>,
    cancel: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    /// Starts the thread; `deliver` is called on it with each result.
    pub fn new(deliver: impl Fn(Done) + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let c = cancel.clone();
        let thread = std::thread::Builder::new()
            .name("worker".into())
            .spawn(move || run(&rx, &c, &deliver))
            .ok();
        Worker {
            tx: Some(tx),
            cancel,
            thread,
        }
    }

    /// Queues `job`. Never blocks. False when the worker thread is not running (it could not
    /// be started); the job is dropped.
    #[must_use]
    pub fn submit(&self, job: Job) -> bool {
        self.thread.as_ref().is_some_and(|t| !t.is_finished())
            && self.tx.as_ref().is_some_and(|tx| tx.send(job).is_ok())
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        self.tx = None;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// `Done::Analysed` for an analysis `$a` (its type is not exported by `lento-control`).
macro_rules! analysed {
    ($song:expr, $a:expr) => {{
        let a = $a;
        Done::Analysed {
            song: $song,
            key: analysis::key_of(&a),
            apply: Box::new(move |v: &mut View| v.apply_analysis(&a)),
        }
    }};
}

/// The analysis in flight: the song it is for and its job (dropping it cancels).
type Running = Option<(u64, analysis::Job)>;

fn run(rx: &Receiver<Job>, cancel: &AtomicBool, deliver: &dyn Fn(Done)) {
    let mut running: Running = None;
    // Q11: the export in flight.
    let mut export: Option<ExportRun> = None;
    // Q10: the stems request in flight.
    let mut stems: Option<crate::stems::Run> = None;
    let send = |d: Done| {
        if !cancel.load(Ordering::Relaxed) {
            deliver(d);
        }
    };
    loop {
        if cancel.load(Ordering::Relaxed) {
            return; // dropping `running` cancels the analysis
        }
        if running.as_ref().is_some_and(|(_, j)| j.is_finished())
            && let Some((song, job)) = running.take()
        {
            send(finished(song, job));
        }
        // Q11:
        if let Some(e) = export.as_mut() {
            for u in e.poll() {
                send(Done::Export(u));
            }
            if e.finished() {
                export = None;
            }
        }
        // Q10:
        if let Some(r) = stems.as_mut() {
            let (updates, ended) = r.poll();
            for (song, run, u) in updates {
                send(Done::Stems(song, run, u));
            }
            if ended {
                stems = None;
            }
        }
        let job = if running.is_some() || export.is_some() || stems.is_some() {
            match rx.recv_timeout(Duration::from_millis(20)) {
                Ok(j) => j,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match rx.recv() {
                Ok(j) => j,
                Err(_) => return,
            }
        };
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        // Q11:
        match job {
            Job::Export(req) => {
                if export.is_none() {
                    export = Some(ExportRun::start(*req));
                }
                continue;
            }
            Job::CancelExport => {
                if let Some(e) = &export {
                    e.cancel();
                }
                continue;
            }
            // Q10: a new request replaces the old one; dropping a run cancels it.
            Job::Stems(req) => {
                drop(stems.take()); // joins the old run first: model runs never overlap
                stems = Some(crate::stems::Run::start(*req));
                continue;
            }
            Job::CancelStems => {
                stems = None;
                continue;
            }
            _ => {}
        }
        if let Some(d) = handle(job, &mut running) {
            send(d);
        }
    }
}

/// Runs one job, catching a panic.
fn handle(job: Job, running: &mut Running) -> Option<Done> {
    match job {
        Job::Open { path, store } => {
            let p = path.clone();
            let result = catch_unwind(AssertUnwindSafe(|| open(&p, store)))
                .unwrap_or_else(|e| Err(panic_text("open", &*e)));
            Some(match result {
                Ok(Probed::Ask { yes, no }) => Done::Relink { path, yes, no },
                Ok(Probed::Ready(ctx)) => Done::Opened {
                    path,
                    result: Ok(ctx),
                },
                Err(e) => Done::Opened {
                    path,
                    result: Err(e),
                },
            })
        }
        Job::Analyse {
            song,
            path,
            pcm,
            cache,
        } => {
            *running = None; // a newer analysis supersedes the old one
            let start = || {
                let id = lento_session::fast_id(&path).map_err(|e| e.to_string())?;
                Ok::<_, String>(analysis::open(Some(&cache), &id, pcm))
            };
            match catch_unwind(AssertUnwindSafe(start)) {
                Ok(Ok(Analysed::Cached(a))) => Some(analysed!(song, *a)),
                Ok(Ok(Analysed::Running(job))) => {
                    *running = Some((song, job));
                    None
                }
                Ok(Err(e)) => Some(Done::Failed(format!("analysis failed: {e}"))),
                Err(e) => Some(Done::Failed(panic_text("analysis", &*e))),
            }
        }
        Job::StopAnalysis => {
            *running = None;
            None
        }
        // Handled by `run` (Q11, Q10).
        Job::Export(_) | Job::CancelExport | Job::Stems(_) | Job::CancelStems => None,
        // Q20:
        Job::Save {
            ctx,
            seq,
            song,
            session,
            manual,
        } => {
            let result = catch_unwind(AssertUnwindSafe(|| write_session(&ctx, seq, &session)))
                .unwrap_or_else(|e| Err(panic_text("save", &*e)));
            Some(Done::Saved {
                manual,
                song,
                result,
            })
        }
        Job::Call { what, f } => catch_unwind(AssertUnwindSafe(f))
            .unwrap_or_else(|e| Some(Done::Failed(panic_text(&what, &*e)))),
    }
}

fn panic_text(what: &str, e: &(dyn std::any::Any + Send)) -> String {
    let msg = e
        .downcast_ref::<&str>()
        .map(|s| (*s).to_owned())
        .or_else(|| e.downcast_ref::<String>().cloned())
        .unwrap_or_default();
    format!("{what} failed: {msg}")
}

fn finished(song: u64, job: analysis::Job) -> Done {
    match job.finish() {
        Ok((a, _warning)) => analysed!(song, a),
        Err(e) => Done::Failed(e),
    }
}

/// What `open` found.
enum Probed {
    Ready(Option<Box<SessionCtx>>),
    Ask {
        yes: Box<SessionCtx>,
        no: Box<SessionCtx>,
    },
}

fn open(path: &std::path::Path, store: Option<Store>) -> Result<Probed, String> {
    match lento_engine::probe(path) {
        Err(e) => Err(e.to_string()),
        Ok(_) => {
            if let Some(s) = &store {
                // The recent list (sidebar); a session save later adds the song's title.
                // (keeping the title an earlier save stored).
                let canon = std::fs::canonicalize(path).ok();
                let title = canon.and_then(|c| {
                    s.recent()
                        .ok()?
                        .into_iter()
                        .find(|r| std::path::Path::new(&r.path) == c)?
                        .title
                });
                let _ = s.touch_recent(path, title.as_deref());
            }
            match store.map(|s| open_song(&s, path)).transpose() {
                Ok(None) => Ok(Probed::Ready(None)),
                Ok(Some(Opened::Ready(ctx))) => Ok(Probed::Ready(Some(ctx))),
                Ok(Some(Opened::Relink { yes, no })) => Ok(Probed::Ask { yes, no }),
                // A broken store must not stop the song: play without a session.
                Err(_) => Ok(Probed::Ready(None)),
            }
        }
    }
}
