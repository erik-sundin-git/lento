// SPDX-License-Identifier: GPL-3.0-or-later
//! The one `worker` thread for slow jobs (song open with its session lookup, song analysis),
//! so the GUI thread never does file I/O or waits on a job. Results go back through the
//! `deliver` callback: in the app that is `CxxQtThread::queue`, in tests a channel.
//!
//! Dropping the [`Worker`] cancels: the running analysis stops, queued jobs are dropped and
//! nothing is delivered after the drop returns.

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
use lento_session::Store;

/// A slow job.
#[derive(Debug)]
pub enum Job {
    /// Probe `path` and look up its session (`store` of `None`: no session).
    Open { path: PathBuf, store: Option<Store> },
    /// Analyse song number `song` (the engine's snapshot counter) at `path` into `cache`.
    Analyse {
        song: u64,
        path: PathBuf,
        pcm: Pcm,
        cache: PathBuf,
    },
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
    Analysed {
        song: u64,
        apply: ApplyAnalysis,
    },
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

    /// Queues `job`. Never blocks.
    pub fn submit(&self, job: Job) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(job);
        }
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

fn run(rx: &Receiver<Job>, cancel: &AtomicBool, deliver: &dyn Fn(Done)) {
    let mut next = None;
    while let Some(job) = next.take().or_else(|| rx.recv().ok()) {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let done = match job {
            Job::Open { path, store } => Some(open(path, store)),
            Job::Analyse {
                song,
                path,
                pcm,
                cache,
            } => analyse(song, &path, pcm, &cache, rx, cancel, &mut next),
        };
        if let Some(d) = done.filter(|_| !cancel.load(Ordering::Relaxed)) {
            deliver(d);
        }
    }
}

fn open(path: PathBuf, store: Option<Store>) -> Done {
    let result = match lento_engine::probe(&path) {
        Err(e) => Err(e.to_string()),
        Ok(_) => match store.map(|s| open_song(&s, &path)).transpose() {
            Ok(None) => Ok(None),
            Ok(Some(Opened::Ready(ctx))) => Ok(Some(ctx)),
            // The relink question has no dialog yet: start a fresh session.
            Ok(Some(Opened::Relink { no, .. })) => Ok(Some(no)),
            // A broken store must not stop the song: play without a session.
            Err(_) => Ok(None),
        },
    };
    Done::Opened { path, result }
}

/// Analyses one song; a newer job arriving meanwhile (or the drop) cancels it, and the newer
/// job goes to `next`.
fn analyse(
    song: u64,
    path: &std::path::Path,
    pcm: Pcm,
    cache: &std::path::Path,
    rx: &Receiver<Job>,
    cancel: &AtomicBool,
    next: &mut Option<Job>,
) -> Option<Done> {
    let id = lento_session::fast_id(path).ok()?;
    let a = match analysis::open(Some(cache), &id, pcm) {
        Analysed::Cached(a) => *a,
        Analysed::Running(job) => loop {
            if cancel.load(Ordering::Relaxed) {
                return None; // dropping `job` cancels it
            }
            if job.is_finished() {
                break job.finish().ok()?.0;
            }
            match rx.recv_timeout(Duration::from_millis(20)) {
                Ok(j) => {
                    *next = Some(j);
                    return None;
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return None,
            }
        },
    };
    Some(Done::Analysed {
        song,
        apply: Box::new(move |v| v.apply_analysis(&a)),
    })
}
