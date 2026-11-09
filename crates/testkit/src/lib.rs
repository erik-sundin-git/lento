// SPDX-License-Identifier: GPL-3.0-or-later
//! Test helpers for the slowdown workspace. Use it only as a dev-dependency:
//!
//! ```toml
//! [dev-dependencies]
//! slowdown-testkit = { path = "../testkit" }
//! ```
//!
//! - [`signal`]: sine, log chirp, click track and stereo test patterns.
//! - [`measure`]: pitch in cents, level, duration and a latency-aligned null test.
//!
//! All analysis functions take mono `&[f32]` and a sample rate in Hz.

pub mod measure;
pub mod signal;

pub use measure::{assert_duration, null_test, pitch_cents};
