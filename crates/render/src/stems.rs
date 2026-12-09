// SPDX-License-Identifier: GPL-3.0-or-later
//! Export with a stem mix (SPEC-DSP-041 AC6): the stems summed by the same
//! `dsp::StemMix` (16-bit) that live playback reads, as a song to render.

use lento_decode::Pcm;
use lento_dsp::{Source, SourceRead, StemMix};
use lento_types::StemLevel;

use crate::RenderError;

/// Frames mixed per read.
const BLOCK: usize = 4096;

/// The mix of `stems` (interleaved f32 at `sample_rate` with `channels`, one slice per stem,
/// held as 16-bit like live playback) at `levels` (one per stem, missing ones neutral),
/// as a complete `Pcm` to pass to [`crate::render`] or [`crate::export`] in place of the
/// song. A fixed mix has no glides, so the render equals live playback with this mix.
/// Allocates a song-sized buffer.
pub fn mix_stems(
    stems: &[&[f32]],
    sample_rate: u32,
    channels: u16,
    levels: &[StemLevel],
) -> Result<Pcm, RenderError> {
    let ch = usize::from(channels);
    let mut mix = StemMix::from_f32(stems, sample_rate, ch)
        .map_err(|_| RenderError::Engine("the stems do not match each other"))?;
    for (i, l) in levels.iter().enumerate().take(mix.stems()) {
        mix.set_gain_db(i, l.gain_db);
        mix.set_mute(i, l.mute);
        mix.set_solo(i, l.solo);
    }
    let mut out = vec![0.0f32; mix.frames() as usize * ch];
    let mut at = 0;
    while at < out.len() {
        let end = (at + BLOCK * ch).min(out.len());
        match mix.read(&mut out[at..end]) {
            SourceRead::Frames(n) if n > 0 => at += n * ch,
            _ => break,
        }
    }
    out.truncate(at);
    Pcm::from_interleaved(sample_rate, channels, &out)
        .ok_or(RenderError::Engine("the stems are too long"))
}
