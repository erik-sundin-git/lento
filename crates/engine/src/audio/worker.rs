// SPDX-License-Identifier: GPL-3.0-or-later
//! The audio worker thread: builds and warms up stretchers, and drops what the real-time
//! threads let go of. Rubber Band R3 allocates heavily in its first `process()` calls
//! (CLAUDE.md rule 3), so this never happens on the DSP thread or the control thread.

use std::thread::JoinHandle;

use crossbeam_channel::{Receiver, Sender};
use slowdown_dsp::stretch::{
    ProcessMode, RubberBand, RubberBandEngine, StretchConfig, StretchError, warm_up,
};
use slowdown_types::Quality;

use super::rt::BLOCK;

/// What a stretcher is built for. A spare fits a chain only if its key matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Key {
    pub rate: u32,
    pub channels: usize,
    pub quality: Quality,
}

/// Build a stretcher for `key` and warm it up. Allocates heavily.
pub(crate) fn build(key: Key) -> Result<RubberBand, StretchError> {
    let cfg = StretchConfig {
        sample_rate: key.rate,
        channels: key.channels,
        max_block: BLOCK,
        mode: ProcessMode::RealTime,
    };
    let mut s = RubberBand::new(cfg, RubberBandEngine::for_quality(key.quality))?;
    warm_up(&mut s);
    Ok(s)
}

/// A finished build.
#[derive(Debug)]
pub(crate) struct Built {
    pub key: Key,
    pub stretcher: Result<RubberBand, StretchError>,
}

enum Job {
    Build(Key),
    Drop(Box<dyn Send>),
}

/// Handle to the worker thread. Dropping it lets the queue drain, then joins.
#[derive(Debug)]
pub(crate) struct Worker {
    jobs: Option<Sender<Job>>,
    pub built: Receiver<Built>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    pub(crate) fn new() -> std::io::Result<Self> {
        let (jobs, rx) = crossbeam_channel::unbounded::<Job>();
        let (tx, built) = crossbeam_channel::unbounded();
        let thread = std::thread::Builder::new()
            .name("engine-audio-worker".into())
            .spawn(move || {
                for job in rx {
                    match job {
                        Job::Build(key) => {
                            let stretcher = build(key);
                            let _ = tx.send(Built { key, stretcher });
                        }
                        Job::Drop(x) => drop(x),
                    }
                }
            })?;
        Ok(Self {
            jobs: Some(jobs),
            built,
            thread: Some(thread),
        })
    }

    /// Ask for a stretcher; it arrives on [`Worker::built`].
    pub(crate) fn build(&self, key: Key) {
        if let Some(j) = &self.jobs {
            let _ = j.send(Job::Build(key));
        }
    }

    /// Drop `x` on the worker thread.
    pub(crate) fn bury<T: Send + 'static>(&self, x: T) {
        if let Some(j) = &self.jobs {
            if let Err(e) = j.send(Job::Drop(Box::new(x))) {
                drop(e.into_inner());
            }
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(h) = self.thread.take() {
            let _ = h.join();
        }
    }
}
