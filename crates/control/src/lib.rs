// SPDX-License-Identifier: GPL-3.0-or-later

//! Toolkit-free control layer shared by `slowdown-gui` and the terminal player (ADR 0006).
//!
//! Empty until M3-03 moves the action set out of `apps/cli/src/play/`.

pub mod viewport;
pub use viewport::Viewport;
