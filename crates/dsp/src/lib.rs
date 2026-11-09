// SPDX-License-Identifier: GPL-3.0-or-later
//! Real-time DSP chain: time-stretch, pitch, EQ, karaoke, limiter (no I/O, no threads).

pub mod chain;
pub mod limiter;
mod ramp;
pub mod stretch;

pub use chain::{Chain, Rendered, Source, SourceRead, SwapError};
pub use limiter::Limiter;
