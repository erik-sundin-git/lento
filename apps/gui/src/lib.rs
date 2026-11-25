// SPDX-License-Identifier: GPL-3.0-or-later
//! `slowdown-gui`: a thin egui layer over the engine. No planner or action logic lives here.

mod app;
mod dialog;
mod files;
mod keys;
pub mod settings;
pub mod slots;
pub mod theme;
pub mod trainer;
pub mod transport;
pub mod value;
pub mod waveform;

pub use app::{App, run};
pub use files::Files;
