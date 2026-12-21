// SPDX-License-Identifier: GPL-3.0-or-later
//! Screenshot arguments for `lento-gui-qt --shot <png> [--size WxH] [--frames N]`.
//!
//! The grab itself happens in `Main.qml` (`contentItem.grabToImage`, so it needs the RHI scene
//! graph: Xvfb + lavapipe, spike S5). This module holds the argument contract the QML reads,
//! so tests and QML agree on the defaults. Comparing and updating goldens is test-side
//! (`tests/gui-qt/snapshot.rs`), so the app has no image-decoding dependency.

/// Default window size of a `--shot` run (wide enough for the future transport and waveform).
pub const DEFAULT_SIZE: (u32, u32) = (1920, 420);

/// Frames rendered before the grab when `--frames` is absent.
pub const DEFAULT_FRAMES: u32 = 5;

/// Exit code when the grab or the file write fails.
pub const EXIT_SHOT_FAILED: i32 = 5;

/// Parse `WxH` (as in `--size 1920x420`).
pub fn parse_size(text: &str) -> Option<(u32, u32)> {
    let (w, h) = text.split_once('x')?;
    let (w, h) = (w.parse().ok()?, h.parse().ok()?);
    (w > 0 && h > 0).then_some((w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sizes() {
        assert_eq!(parse_size("1920x420"), Some(DEFAULT_SIZE));
        assert_eq!(parse_size("0x5"), None);
        assert_eq!(parse_size("abc"), None);
    }
}
