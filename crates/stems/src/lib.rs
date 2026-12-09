// SPDX-License-Identifier: GPL-3.0-or-later
//! Stem separation (SPEC-DSP-041): a named, ordered stem list (never a fixed count), the
//! [`StemSeparator`] trait, a deterministic [`FakeSeparator`], a cancellable background
//! [`SeparationJob`] and a FLAC [`StemCache`]. No model code lives here.

mod cache;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
mod external;
mod fake;
mod job;
mod models;
mod types;

pub use cache::{StemCache, StemKey};
#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub use external::{ExternalSeparator, ExternalTool};
pub use fake::FakeSeparator;
pub use job::{JobResult, SeparationJob};
pub use models::{DEFAULT_MODEL_ID, MODELS, ModelInfo, ModelStore, default_model, model};
pub use types::{Stem, StemAudio, StemError, StemName, StemSeparator, StemSet, Stems};
