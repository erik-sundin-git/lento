// SPDX-License-Identifier: GPL-3.0-or-later
//! A song's stems, ready to play (SPEC-DSP-041): see [`StemTracks`].

use std::sync::{Arc, Mutex, PoisonError};

use lento_dsp::{StemMix, StemPcm};

use crate::EngineError;

/// A song's stems as 16-bit audio, built off the control thread and handed to the engine
/// with [`Command::LoadStems`](crate::Command::LoadStems), which takes them (a clone shares
/// them: only one load gets them). Any number of stems ≥ 1, in the order the mixer
/// commands index them. The 16-bit samples are shared, never copied: [`StemTracks::pcm`]
/// hands the same buffers to an export (`lento_render::mix_stems`).
#[derive(Clone)]
pub struct StemTracks {
    mix: Arc<Mutex<Option<StemMix>>>,
    pcm: StemPcm,
    stems: usize,
    rate: u32,
    channels: u16,
}

impl StemTracks {
    /// `stems`: one interleaved f32 slice per stem (e.g. `lento_stems::Stems`, in order),
    /// all at the song's `sample_rate` and `channels`, the same length. Converts to 16-bit
    /// (the f32 stems can be dropped afterwards); allocates and takes a while for a long
    /// song: call it off the engine's threads.
    pub fn new(stems: &[&[f32]], sample_rate: u32, channels: u16) -> Result<Self, EngineError> {
        let pcm = StemPcm::from_f32(stems, sample_rate, usize::from(channels))
            .map_err(|_| EngineError::Stems("the stems do not match each other"))?;
        let mix = StemMix::from_pcm(&pcm);
        Ok(Self {
            stems: mix.stems(),
            mix: Arc::new(Mutex::new(Some(mix))),
            pcm,
            rate: sample_rate,
            channels,
        })
    }

    /// Names the stems (in order) so nested ones (`vocals/lead`, ADR 0011) nest under their
    /// loaded parent: while a parent has children loaded it is not summed, and its gain, mute
    /// and solo carry to the children. The engine and [`StemTracks::pcm`] (the export) apply
    /// the same rule. Without this call every stem is a plain one. Allocates.
    pub fn nested<S: AsRef<str>>(mut self, names: &[S]) -> Result<Self, EngineError> {
        self.pcm = self
            .pcm
            .clone()
            .nested(names)
            .map_err(|_| EngineError::Stems("one name per stem is needed"))?;
        Ok(self)
    }

    /// The 16-bit stems the engine plays, the same buffers (cloning it copies no samples):
    /// pass them to `lento_render::mix_stems` to export the same mix. Valid also after
    /// `LoadStems` took the mix.
    pub fn pcm(&self) -> &StemPcm {
        &self.pcm
    }

    /// The number of stems.
    pub fn len(&self) -> usize {
        self.stems
    }

    /// Never true: there is at least one stem.
    pub fn is_empty(&self) -> bool {
        self.stems == 0
    }

    pub(crate) fn format(&self) -> (u32, u16) {
        (self.rate, self.channels)
    }

    /// The mix moved into tracks of their own (control thread only): `None` once taken.
    pub(crate) fn claim(&self) -> Option<StemTracks> {
        let mix = self.take()?;
        Some(Self {
            mix: Arc::new(Mutex::new(Some(mix))),
            ..self.clone()
        })
    }

    /// The mix, once (control thread only).
    pub(crate) fn take(&self) -> Option<StemMix> {
        self.mix
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }
}

impl PartialEq for StemTracks {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.mix, &other.mix)
    }
}

impl std::fmt::Debug for StemTracks {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StemTracks")
            .field("stems", &self.stems)
            .field("rate", &self.rate)
            .field("channels", &self.channels)
            .finish_non_exhaustive()
    }
}
