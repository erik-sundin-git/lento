// SPDX-License-Identifier: GPL-3.0-or-later
//! Real-time DSP: time-stretch and pitch shift (`stretch`), the processing chain (`chain`)
//! and the output limiter (`limiter`). No I/O, no threads.

pub mod chain;
pub mod limiter;
mod ramp;
pub mod stretch;

pub use chain::{Chain, Rendered, Source, SourceRead, SwapError};
pub use limiter::Limiter;
