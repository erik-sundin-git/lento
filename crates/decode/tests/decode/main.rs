// SPDX-License-Identifier: GPL-3.0-or-later
//! One integration-test binary per crate (fewer link steps); see CLAUDE.md.
mod channels;
#[path = "../common/mod.rs"]
mod common;
mod decode;
mod trims;
