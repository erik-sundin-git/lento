// SPDX-License-Identifier: GPL-3.0-or-later
//! One integration-test binary per crate (fewer link steps); see CLAUDE.md.
mod audio;
#[path = "../common/mod.rs"]
mod common;
mod effects;
mod extras;
mod loading;
mod stems;
mod transitions;
