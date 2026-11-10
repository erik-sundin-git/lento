// SPDX-License-Identifier: GPL-3.0-or-later
//! Live playback: the real-time parts (the next commit adds `AudioPlayback`).
#![allow(dead_code)]

mod position;
mod rt;
mod worker;

#[cfg(test)]
mod rt_tests;

#[cfg(test)]
use crate::Params;
#[cfg(test)]
use slowdown_audio_out::DEFAULT_BUFFER_FRAMES;
#[cfg(test)]
use std::sync::atomic::Ordering;
