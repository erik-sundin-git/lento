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
    nested: bool,
}

impl FakeSeparator {
    pub fn new(n: usize) -> Self {
        Self {
            n: n.max(1),
            delay: Duration::ZERO,
            nested: false,
        }
    }
    /// Nested mode (ADR 0011, a second pass over a parent stem): the same split into `n`
    /// children named `child1..childN`, model id `fake-nested`. The children sum exactly to
    /// the parent stem they were split from.
    pub fn nested(n: usize) -> Self {
        Self {
            nested: true,
            ..Self::new(n)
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
        if self.nested { "fake-nested" } else { "fake" }
    }
    fn stem_names(&self) -> Vec<StemName> {
        let prefix = if self.nested { "child" } else { "stem" };
        (1..=self.n)
            .map(|i| StemName::new(format!("{prefix}{i}")))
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
        // Reads chunk by chunk (no whole-song copy first), so cancel is seen within one chunk
        // even for a long song on a loaded machine.
        let ch = usize::from(pcm.channels());
        let frames = pcm.frames_ready() as usize;
        // One zeroed allocation per stem (lazy pages); `vec![v; n]` would memcpy `v` n-1 times.
        let mut out: Vec<Vec<f32>> = (0..self.n).map(|_| vec![0.0f32; frames * ch]).collect();
        let mut buf = vec![0.0f32; CHUNK_FRAMES * ch];
        let mut start = 0;
        while start < frames {
            if cancel.load(Ordering::Relaxed) {
                return Err(StemError::Cancelled);
            }
            let end = (start + CHUNK_FRAMES).min(frames);
            let got = pcm.read(start as u64, &mut buf[..(end - start) * ch]);
            let end = start + got.min(end - start);
            for f in start..end {
                let i = (f - start) * ch;
                out[f % self.n][f * ch..(f + 1) * ch].copy_from_slice(&buf[i..i + ch]);
            }
            if end == start {
                break;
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
