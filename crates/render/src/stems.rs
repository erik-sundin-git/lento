// SPDX-License-Identifier: GPL-3.0-or-later
//! Export with a stem mix (SPEC-DSP-041 AC6): the stems summed by the same
//! `dsp::StemMix` (16-bit) that live playback reads, as a song to render.

use std::sync::atomic::{AtomicBool, Ordering};

use lento_decode::Pcm;
use lento_dsp::{Source, SourceRead, StemMix, StemPcm};
use lento_types::StemLevel;

use crate::RenderError;

/// Frames mixed per read.
const BLOCK: usize = 4096;

/// The mix of `stems` (the shared 16-bit stems live playback reads, e.g.
/// `lento_engine::StemTracks::pcm`; no sample is copied) at `levels` (one per stem, missing
/// ones neutral), as a complete `Pcm` to pass to [`crate::render`] or [`crate::export`] in
/// place of the song. A fixed mix has no glides, so the render equals live playback with
/// this mix. Allocates a song-sized f32 buffer.
pub fn mix_stems(stems: &StemPcm, levels: &[StemLevel]) -> Result<Pcm, RenderError> {
    mix_stems_cancellable(stems, levels, &AtomicBool::new(false))
}

/// [`mix_stems`] that checks `cancel` before every block and returns
/// [`RenderError::Cancelled`] once it is set (the background export uses it, so Cancel does
/// not wait for a pass over the whole song).
pub(crate) fn mix_stems_cancellable(
    stems: &StemPcm,
    levels: &[StemLevel],
    cancel: &AtomicBool,
) -> Result<Pcm, RenderError> {
    let ch = stems.channels();
    let mut mix = StemMix::from_pcm(stems);
    // Nested stems (ADR 0011): the same rule as live playback (a parent with children loaded
    // is not summed; its mute, solo and gain carry to the children).
    let mut set = levels.to_vec();
    set.resize(stems.stems(), StemLevel::default());
    let levels = stems.resolve(&set);
    for (i, l) in levels.iter().enumerate().take(mix.stems()) {
        mix.set_gain_db(i, l.gain_db);
        mix.set_mute(i, l.mute);
        mix.set_solo(i, l.solo);
    }
    let mut out = vec![0.0f32; mix.frames() as usize * ch];
    let mut at = 0;
    while at < out.len() {
        if cancel.load(Ordering::Relaxed) {
            return Err(RenderError::Cancelled);
        }
        let end = (at + BLOCK * ch).min(out.len());
        match mix.read(&mut out[at..end]) {
            SourceRead::Frames(n) if n > 0 => at += n * ch,
            _ => break,
        }
    }
    out.truncate(at);
    let channels = u16::try_from(ch).map_err(|_| RenderError::Engine("too many channels"))?;
    Pcm::from_interleaved(stems.sample_rate(), channels, &out)
        .ok_or(RenderError::Engine("the stems are too long"))
}
