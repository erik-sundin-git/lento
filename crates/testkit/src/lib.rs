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
//! - [`clicks`]: click and discontinuity detection.
//! - [`onset`]: onset-based transient timing.
//! - [`seam`]: loop-seam click checks, BPM click tracks and beat-interval assertions.
//! - [`rt`]: [`assert_no_alloc`] for real-time code. It installs a global allocator,
//!   so it sits behind the default `alloc-check` feature.
//! - [`fixtures`]: [`fixture`] returns the path of a generated format fixture.
//!
//! All analysis functions take mono `&[f32]` and a sample rate in Hz.

pub mod clicks;
pub mod fixtures;
pub mod measure;
pub mod onset;
#[cfg(feature = "alloc-check")]
pub mod rt;
pub mod seam;
pub mod signal;

pub use clicks::{assert_no_clicks, find_clicks};
pub use fixtures::fixture;
pub use measure::{assert_duration, null_test, pitch_cents};
pub use onset::{assert_onsets, audible_onsets, onsets};
#[cfg(feature = "alloc-check")]
pub use rt::assert_no_alloc;
pub use seam::{assert_beat_intervals, assert_no_seam_clicks, bpm_click_track, onset_tolerance};
