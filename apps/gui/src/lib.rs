// SPDX-License-Identifier: GPL-3.0-or-later
//! `lento-gui`: a thin egui layer over the engine. No planner or action logic lives here.

#[macro_use]
mod i18n;
mod app;
mod dialog;
mod drawer;
mod errtext;
mod export_panel;
mod export_settings;
mod extras;
mod files;
mod first_run;
mod keys;
mod loops_panel;
mod menu;
pub mod mix_panel;
mod playlists;
pub mod settings;
mod sidebar;
pub mod slots;
mod stage;
pub mod stems_panel;
pub mod theme;
pub mod trainer;
mod trainer_panel;
pub mod transport;
pub mod value;
pub mod waveform;
mod writable;

pub use app::{App, run};
pub use files::Files;
