// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for `lento-gui-qt`: the binary runs as a child process (Qt wants its
//! application object on the main thread), headless.
//!
//! Shared helpers are in `harness`. Platform: `offscreen` by default, so `cargo xtask check` opens no window on a desktop. The
//! Qt CI job runs under Xvfb with `LENTO_QT_TEST_PLATFORM=xcb` and lavapipe (the RHI path the
//! snapshots need, spike S5).

// Links the library, and with it the cxx-qt C++ objects the test binary must resolve.
use lento_gui_qt as _;

mod a11y;
mod files;
mod harness;
mod keys;
mod loops;
mod pages;
mod player;
mod presenter;
mod q11;
mod q11_view;
mod q15;
mod q21;
mod qmltest;
mod smoke;
mod snapshot;
mod stage;
mod stems;
mod tr_style;
mod wave;
mod wave_input;
mod wave_view;
