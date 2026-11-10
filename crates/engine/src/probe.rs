// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only file inspection for front ends that only need the song's properties.

use std::path::Path;

use slowdown_decode::{DecodeError, SongInfo};

/// Opens `path`, reads its properties (format, rate, channels, duration, tags) and
/// closes it again without decoding any audio.
pub fn probe(path: &Path) -> Result<SongInfo, DecodeError> {
    slowdown_decode::open(path).map(|s| s.info().clone())
}
