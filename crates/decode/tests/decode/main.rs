// SPDX-License-Identifier: GPL-3.0-or-later
//! One integration-test binary per crate (fewer link steps); see CLAUDE.md.
#[path = "../common/mod.rs"]
mod common;
mod channels;
mod decode;
mod trims;
