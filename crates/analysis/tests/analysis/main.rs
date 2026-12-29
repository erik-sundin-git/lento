// SPDX-License-Identifier: GPL-3.0-or-later
//! Tempo, beat, downbeat and key detection on generated signals.

#![allow(clippy::unwrap_used)] // Tests panic on purpose.

mod accuracy;
mod beats;
mod key;
mod robust;
mod signals;
