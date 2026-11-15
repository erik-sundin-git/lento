// SPDX-License-Identifier: GPL-3.0-or-later
//! `slowdown-gui`: a thin egui layer over the engine. No planner or action logic lives here.

mod app;
pub mod theme;
pub mod transport;
pub mod value;
pub mod waveform;

pub use app::{App, run};
