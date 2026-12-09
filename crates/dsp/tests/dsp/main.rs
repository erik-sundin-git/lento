// SPDX-License-Identifier: GPL-3.0-or-later
//! One integration-test binary per crate (fewer link steps); see CLAUDE.md.
mod budget;
mod chain;
mod chain_fx;
#[path = "../chain_util/mod.rs"]
mod chain_util;
#[path = "../common/mod.rs"]
mod common;
mod eq;
mod gap;
mod limiter;
mod loop_reader;
mod matrix;
mod no_alloc;
mod stem_mix;
mod stretch;
mod switch;
