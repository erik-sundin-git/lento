// SPDX-License-Identifier: GPL-3.0-or-later
//! Real-time DSP: time-stretch and pitch shift (`stretch`), the processing chain (`chain`),
//! the A-B loop source reader (`loop_reader`), the gap and count-in stage (`gap`), the
//! channel matrix (`matrix`), the stem mixer (`stem_mix`) and the output limiter
//! (`limiter`). No I/O, no threads.

pub mod chain;
pub mod eq;
pub mod gap;
pub mod limiter;
pub mod loop_reader;
pub mod loudness;
pub mod matrix;
mod ramp;
pub mod resample;
pub mod stem_mix;
pub mod stretch;

pub use chain::{Chain, Rendered, Seam, Source, SourceRead, SwapError};
pub use gap::GapLen;
pub use limiter::Limiter;
pub use loop_reader::{LoopReader, SeekSource};
pub use matrix::{ChannelMode, Matrix};
pub use stem_mix::{StemMix, StemMixError, StemPcm};
