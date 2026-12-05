// SPDX-License-Identifier: GPL-3.0-or-later
//! Deterministic fake separator for tests: round-robin frame split.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use lento_decode::Pcm;

use crate::{Stem, StemAudio, StemError, StemName, StemSeparator, Stems};

const CHUNK_FRAMES: usize = 4096;

/// Splits into `n` stems named `stem1..stemN`: frame `f` goes to stem `f % n`, so the stems
/// sum exactly to the input (all other positions are 0.0).
#[derive(Debug)]
pub struct FakeSeparator {
    n: usize,
    delay: Duration,
}

impl FakeSeparator {
    pub fn new(n: usize) -> Self {
        Self {
            n: n.max(1),
            delay: Duration::ZERO,
        }
    }
    /// Artificial sleep per 4096-frame chunk (for job tests).
    pub fn with_chunk_delay(mut self, delay: Duration) -> Self {
        self.delay = delay;
        self
    }
}

impl StemSeparator for FakeSeparator {
    fn model_id(&self) -> &str {
        "fake"
    }
    fn stem_names(&self) -> Vec<StemName> {
        (1..=self.n)
            .map(|i| StemName::new(format!("stem{i}")))
            .collect()
    }
    fn separate(
        &mut self,
        pcm: &Pcm,
        progress: &dyn Fn(f32),
        cancel: &AtomicBool,
    ) -> Result<Stems, StemError> {
        if !pcm.is_complete() {
            return Err(StemError::Model("input not fully decoded".into()));
        }
        let input = pcm.to_interleaved();
        let ch = usize::from(pcm.channels());
        let frames = input.len() / ch;
        let mut out = vec![vec![0.0f32; input.len()]; self.n];
        let mut start = 0;
        while start < frames {
            if cancel.load(Ordering::Relaxed) {
                return Err(StemError::Cancelled);
            }
            let end = (start + CHUNK_FRAMES).min(frames);
            for f in start..end {
                out[f % self.n][f * ch..(f + 1) * ch].copy_from_slice(&input[f * ch..(f + 1) * ch]);
            }
            start = end;
            if !self.delay.is_zero() {
                std::thread::sleep(self.delay);
            }
            progress(start as f32 / frames as f32);
        }
        let names = self.stem_names();
        Stems::new(
            names
                .into_iter()
                .zip(out)
                .map(|(name, samples)| Stem {
                    name,
                    pcm: StemAudio {
                        sample_rate: pcm.sample_rate(),
                        channels: pcm.channels(),
                        samples,
                    },
                })
                .collect(),
        )
    }
}
