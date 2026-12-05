// SPDX-License-Identifier: GPL-3.0-or-later
//! Background separation job: own thread, progress, cancel, optional cache write.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::thread::JoinHandle;

use lento_decode::Pcm;

use crate::{StemCache, StemError, StemKey, StemSeparator, Stems};

/// Result of a finished job. A failed cache write does not lose the stems.
#[derive(Debug)]
pub struct JobResult {
    pub stems: Stems,
    pub cache_error: Option<StemError>,
}

#[derive(Debug)]
pub struct SeparationJob {
    handle: JoinHandle<Result<JobResult, StemError>>,
    cancel: Arc<AtomicBool>,
    progress: Arc<AtomicU32>,
    updates: Arc<AtomicU64>,
}

impl SeparationJob {
    /// Start `separator` on its own thread. With `cache`, the stems are stored under `key`
    /// on success; a cancelled job writes nothing.
    pub fn spawn(
        mut separator: Box<dyn StemSeparator>,
        pcm: Pcm,
        cache: Option<(StemCache, StemKey)>,
    ) -> Self {
        let cancel = Arc::new(AtomicBool::new(false));
        let progress = Arc::new(AtomicU32::new(0f32.to_bits()));
        let updates = Arc::new(AtomicU64::new(0));
        let (c, p, u) = (cancel.clone(), progress.clone(), updates.clone());
        let handle = std::thread::Builder::new()
            .name("lento-stems".into())
            .spawn(move || {
                let report = |f: f32| {
                    p.store(f.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
                    u.fetch_add(1, Ordering::Relaxed);
                };
                let stems = separator.separate(&pcm, &report, &c)?;
                if c.load(Ordering::Relaxed) {
                    return Err(StemError::Cancelled);
                }
                let cache_error = match cache {
                    Some((cache, key)) => match cache.store(&key, &stems, &c) {
                        Err(StemError::Cancelled) => return Err(StemError::Cancelled),
                        r => r.err(),
                    },
                    None => None,
                };
                Ok(JobResult { stems, cache_error })
            })
            .expect("spawn stems thread");
        Self {
            handle,
            cancel,
            progress,
            updates,
        }
    }

    /// Latest progress, 0.0..=1.0.
    pub fn progress(&self) -> f32 {
        f32::from_bits(self.progress.load(Ordering::Relaxed))
    }
    /// How many progress reports the separator has made so far.
    pub fn updates(&self) -> u64 {
        self.updates.load(Ordering::Relaxed)
    }
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
    pub fn is_finished(&self) -> bool {
        self.handle.is_finished()
    }
    pub fn join(self) -> Result<JobResult, StemError> {
        self.handle
            .join()
            .unwrap_or_else(|_| Err(StemError::Model("separator thread panicked".into())))
    }
}
