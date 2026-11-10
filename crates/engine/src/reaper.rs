// SPDX-License-Identifier: GPL-3.0-or-later
//! Drops things whose destructors may block, off the thread that lets go of them.
//!
//! Dropping a `DecodeJob` cancels and joins its thread; a decoder stuck on slow I/O (a
//! hung network mount, a FIFO) would block the control thread with it (M1-09a review).

use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crossbeam_channel::Sender;

type Corpse = Box<dyn Send>;

/// A thread that drops what it is given.
#[derive(Debug)]
pub(crate) struct Reaper {
    tx: Option<Sender<Corpse>>,
    thread: Option<JoinHandle<()>>,
}

impl Reaper {
    /// Start the thread. If it cannot start, [`Reaper::bury`] drops in place.
    pub(crate) fn new(name: &str) -> Self {
        let (tx, rx) = crossbeam_channel::unbounded::<Corpse>();
        let thread = std::thread::Builder::new()
            .name(name.into())
            .spawn(move || rx.into_iter().for_each(drop))
            .ok();
        let tx = thread.is_some().then_some(tx);
        Self { tx, thread }
    }

    /// Drop `x` on the reaper thread.
    pub(crate) fn bury<T: Send + 'static>(&self, x: T) {
        match &self.tx {
            Some(tx) => {
                if let Err(e) = tx.send(Box::new(x)) {
                    drop(e.into_inner());
                }
            }
            None => drop(x),
        }
    }

    /// Stop taking work and wait until `deadline` for what is queued to be dropped. A
    /// destructor still blocked then is left to finish on its own.
    pub(crate) fn finish(&mut self, deadline: Instant) {
        self.tx = None;
        let Some(h) = self.thread.take() else { return };
        while !h.is_finished() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(1));
        }
        if h.is_finished() {
            let _ = h.join();
        }
    }
}

impl Drop for Reaper {
    fn drop(&mut self) {
        self.finish(Instant::now() + Duration::from_secs(1));
    }
}
