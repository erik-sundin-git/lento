// SPDX-License-Identifier: GPL-3.0-or-later
//! Stem separation (SPEC-DSP-041): a named, ordered stem list (never a fixed count), the
//! [`StemSeparator`] trait, a deterministic [`FakeSeparator`], a cancellable background
//! [`SeparationJob`], a FLAC [`StemCache`], model-independent [`chunk`]ing and, with the
//! `onnx` feature (default), the built-in HTDemucs [`OnnxSeparator`] (ADR 0008).

mod cache;
pub mod chunk;
#[cfg(not(any(target_os = "ios", target_os = "android")))]
mod external;
mod fake;
mod job;
mod models;
#[cfg(feature = "onnx")]
mod onnx;
mod types;

pub use cache::{StemCache, StemKey};
#[cfg(not(any(target_os = "ios", target_os = "android")))]
pub use external::{
    ExternalSeparator, ExternalTool, LEAD_BACKING_DEFAULT, LEAD_BACKING_FAST, LEAD_BACKING_PROFILES,
    LeadBackingProfile, lead_backing_profile,
};
pub use fake::FakeSeparator;
pub use job::{JobResult, SeparationJob};
pub use models::{DEFAULT_MODEL_ID, MODELS, ModelInfo, ModelStore, default_model, model};
#[cfg(feature = "onnx")]
pub use onnx::{DEFAULT_THREADS, MODEL_RATE, OnnxSeparator, default_library_path};
pub use types::{Stem, StemAudio, StemError, StemName, StemSeparator, StemSet, Stems};
