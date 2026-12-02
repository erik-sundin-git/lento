// SPDX-License-Identifier: GPL-3.0-or-later
//! One integration-test binary per crate (fewer link steps); see CLAUDE.md.
#[path = "../common/mod.rs"]
mod common;
#[path = "../chain_util/mod.rs"]
mod chain_util;
mod budget;
mod chain_fx;
mod chain;
mod eq;
mod gap;
mod limiter;
mod loop_reader;
mod matrix;
mod no_alloc;
mod stretch;
mod switch;
