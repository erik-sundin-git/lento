// SPDX-License-Identifier: GPL-3.0-or-later
//! Ctrl-C (SIGINT) as a flag. A one-function C declaration keeps this free of extra
//! crates; the handler only stores to an atomic, which is async-signal-safe.

use std::sync::atomic::AtomicBool;

/// Set when the user interrupts the process. Pass to `render` as its cancel flag.
pub static INTERRUPTED: AtomicBool = AtomicBool::new(false);

#[cfg(unix)]
mod imp {
    use std::sync::atomic::Ordering;

    use super::INTERRUPTED;

    const SIGINT: i32 = 2;
    const SIG_DFL: usize = 0;

    unsafe extern "C" {
        fn signal(signum: i32, handler: usize) -> usize;
    }

    extern "C" fn on_sigint(_: i32) {
        INTERRUPTED.store(true, Ordering::Relaxed);
        // A second Ctrl-C kills the process.
        // SAFETY: `signal` is async-signal-safe.
        unsafe {
            signal(SIGINT, SIG_DFL);
        }
    }

    pub fn install() {
        // SAFETY: `signal` is given a valid `extern "C" fn(i32)` that only does an
        // atomic store. The previous handler is not needed.
        unsafe {
            signal(SIGINT, on_sigint as extern "C" fn(i32) as usize);
        }
    }
}

#[cfg(not(unix))]
mod imp {
    pub fn install() {}
}

/// Route SIGINT to [`INTERRUPTED`] instead of killing the process, so a render can
/// remove its partial file first.
pub fn install() {
    imp::install();
}
