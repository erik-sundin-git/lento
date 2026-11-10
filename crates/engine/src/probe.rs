// SPDX-License-Identifier: GPL-3.0-or-later
//! Read-only file inspection for front ends that only need the song's properties.

use std::path::Path;

use slowdown_decode::{DecodeError, DecodeJob, SongInfo};

/// Opens `path`, reads its properties (format, rate, channels, duration, tags) and
/// closes it again without decoding any audio.
pub fn probe(path: &Path) -> Result<SongInfo, DecodeError> {
    slowdown_decode::open(path).map(|s| s.info().clone())
}

/// Opens `path` and starts decoding it on a background thread, returning the song's
/// properties and the running [`DecodeJob`] (for offline front ends such as `render`).
pub fn start_decode(path: &Path) -> Result<(SongInfo, DecodeJob), DecodeError> {
    let source = slowdown_decode::open(path)?;
    let info = source.info().clone();
    Ok((info, source.spawn(|_| {})))
}
