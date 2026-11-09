// SPDX-License-Identifier: GPL-3.0-or-later
//! The decoded song in RAM: interleaved f32 in fixed-size chunks, readable while it grows.

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

/// Frames per chunk: 1.36 s at 48 kHz. The decoded prefix grows in steps of this size.
pub const CHUNK_FRAMES: usize = 1 << 16;
/// Chunk slots per song: 2^31 frames, over 12 hours at 48 kHz.
const MAX_CHUNKS: usize = 1 << 15;

const DECODING: u8 = 0;
const COMPLETE: u8 = 1;
const STOPPED: u8 = 2;

#[derive(Debug)]
struct Inner {
    sample_rate: u32,
    channels: u16,
    chunks: Box<[OnceLock<Box<[f32]>>]>,
    frames: AtomicU64,
    state: AtomicU8,
}

/// Shared handle to decoded audio. Cloning is cheap. All reads are lock-free and
/// allocation-free, so the DSP thread may read the prefix while decoding continues.
#[derive(Clone, Debug)]
pub struct Pcm(Arc<Inner>);

impl Pcm {
    /// Sample rate in Hz.
    pub fn sample_rate(&self) -> u32 {
        self.0.sample_rate
    }

    /// Interleaved channels per frame, as in the file.
    pub fn channels(&self) -> u16 {
        self.0.channels
    }

    /// Frames decoded and readable so far. Final once [`Pcm::is_complete`] is true.
    pub fn frames_ready(&self) -> u64 {
        self.0.frames.load(Ordering::Acquire)
    }

    /// True once the whole file is decoded.
    pub fn is_complete(&self) -> bool {
        self.0.state.load(Ordering::Acquire) == COMPLETE
    }

    /// True if decoding ended early (error or cancel). The prefix stays readable.
    pub fn is_stopped(&self) -> bool {
        self.0.state.load(Ordering::Acquire) == STOPPED
    }

    /// Duration of the frames ready so far, in seconds.
    pub fn duration_secs(&self) -> f64 {
        self.frames_ready() as f64 / self.sample_rate() as f64
    }

    /// The frame for source time `secs`, rounded to the nearest frame and clamped to
    /// `0..=frames_ready()`. This is the sample-accurate seek (SPEC-PLAY-002 AC2).
    pub fn frame_at(&self, secs: f64) -> u64 {
        let f = (secs * self.sample_rate() as f64).round();
        if f.is_nan() || f <= 0.0 {
            0
        } else {
            (f as u64).min(self.frames_ready())
        }
    }

    /// `rt-critical`. Copy interleaved frames starting at `start` into `out` (whole frames
    /// only). Returns the number of frames copied, fewer than requested at the decoded end.
    pub fn read(&self, start: u64, out: &mut [f32]) -> usize {
        let ch = self.channels() as usize;
        let end = self.frames_ready();
        let mut pos = start;
        let mut done = 0;
        let want = out.len() / ch;
        while done < want && pos < end {
            let (ci, off) = ((pos as usize) / CHUNK_FRAMES, (pos as usize) % CHUNK_FRAMES);
            let Some(chunk) = self.0.chunks.get(ci).and_then(OnceLock::get) else {
                break;
            };
            let n = (chunk.len() / ch - off)
                .min(want - done)
                .min((end - pos) as usize);
            out[done * ch..(done + n) * ch].copy_from_slice(&chunk[off * ch..(off + n) * ch]);
            done += n;
            pos += n as u64;
        }
        done
    }

    /// Copy everything decoded so far into one interleaved vector.
    pub fn to_interleaved(&self) -> Vec<f32> {
        let mut v = vec![0.0; self.frames_ready() as usize * self.channels() as usize];
        let n = self.read(0, &mut v);
        v.truncate(n * self.channels() as usize);
        v
    }
}

/// A playback position over a [`Pcm`].
#[derive(Clone, Debug)]
pub struct Cursor {
    pcm: Pcm,
    pos: u64,
}

impl Cursor {
    /// A cursor at frame 0.
    pub fn new(pcm: Pcm) -> Self {
        Self { pcm, pos: 0 }
    }

    /// Current frame.
    pub fn position(&self) -> u64 {
        self.pos
    }

    /// Jump to source time `secs` (see [`Pcm::frame_at`]).
    pub fn seek(&mut self, secs: f64) {
        self.pos = self.pcm.frame_at(secs);
    }

    /// `rt-critical`. Read the next frames into `out`; returns the frames read.
    pub fn read(&mut self, out: &mut [f32]) -> usize {
        let n = self.pcm.read(self.pos, out);
        self.pos += n as u64;
        n
    }
}

/// The decoder thread's side: fills chunks and publishes them.
#[derive(Debug)]
pub(crate) struct PcmWriter {
    pcm: Pcm,
    cur: Vec<f32>,
    next_chunk: usize,
}

/// More frames than the chunk table holds.
#[derive(Debug)]
pub(crate) struct TooLong;

impl PcmWriter {
    pub(crate) fn new(sample_rate: u32, channels: u16) -> Self {
        let inner = Inner {
            sample_rate,
            channels: channels.max(1),
            chunks: (0..MAX_CHUNKS).map(|_| OnceLock::new()).collect(),
            frames: AtomicU64::new(0),
            state: AtomicU8::new(DECODING),
        };
        Self {
            pcm: Pcm(Arc::new(inner)),
            cur: Vec::with_capacity(CHUNK_FRAMES * channels.max(1) as usize),
            next_chunk: 0,
        }
    }

    pub(crate) fn pcm(&self) -> &Pcm {
        &self.pcm
    }

    /// Frames pushed so far, published or not.
    pub(crate) fn frames(&self) -> u64 {
        (self.next_chunk * CHUNK_FRAMES + self.cur.len() / self.pcm.channels() as usize) as u64
    }

    /// Append interleaved samples (whole frames).
    pub(crate) fn push(&mut self, mut samples: &[f32]) -> Result<(), TooLong> {
        let cap = CHUNK_FRAMES * self.pcm.channels() as usize;
        while !samples.is_empty() {
            let n = (cap - self.cur.len()).min(samples.len());
            self.cur.extend_from_slice(&samples[..n]);
            samples = &samples[n..];
            if self.cur.len() == cap {
                self.publish()?;
            }
        }
        Ok(())
    }

    fn publish(&mut self) -> Result<(), TooLong> {
        if self.cur.is_empty() {
            return Ok(());
        }
        let slot = self.pcm.0.chunks.get(self.next_chunk).ok_or(TooLong)?;
        let cap = self.cur.capacity();
        let full = std::mem::replace(&mut self.cur, Vec::with_capacity(cap));
        let frames = (full.len() / self.pcm.channels() as usize) as u64;
        let _ = slot.set(full.into_boxed_slice());
        self.next_chunk += 1;
        self.pcm.0.frames.fetch_add(frames, Ordering::Release);
        Ok(())
    }

    /// Publish the tail and mark the audio complete (`ok`) or stopped early.
    pub(crate) fn finish(mut self, ok: bool) -> Pcm {
        let ok = ok && self.publish().is_ok();
        let state = if ok { COMPLETE } else { STOPPED };
        self.pcm.0.state.store(state, Ordering::Release);
        self.pcm
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp(frames: usize) -> Vec<f32> {
        (0..frames * 2).map(|i| i as f32).collect()
    }

    #[test]
    fn reads_across_chunks_while_growing() {
        let mut w = PcmWriter::new(48_000, 2);
        let src = ramp(CHUNK_FRAMES * 2 + 100);
        w.push(&src[..(CHUNK_FRAMES + 10) * 2]).expect("push");
        let pcm = w.pcm().clone();
        assert_eq!(
            pcm.frames_ready(),
            CHUNK_FRAMES as u64,
            "one chunk published"
        );
        assert!(!pcm.is_complete());
        w.push(&src[(CHUNK_FRAMES + 10) * 2..]).expect("push");
        let pcm = w.finish(true);
        assert!(pcm.is_complete());
        assert_eq!(pcm.frames_ready(), (CHUNK_FRAMES * 2 + 100) as u64);
        assert_eq!(pcm.to_interleaved(), src);
        let mut out = vec![0.0; 20];
        let start = CHUNK_FRAMES as u64 - 3;
        assert_eq!(pcm.read(start, &mut out), 10);
        assert_eq!(out[0], (start * 2) as f32);
        assert_eq!(out[19], (start * 2 + 19) as f32);
    }

    /// SPEC-PLAY-002 AC2: a seek lands on the exact frame, clamped to the song.
    #[test]
    fn seek_is_sample_accurate_and_clamped() {
        let mut w = PcmWriter::new(48_000, 2);
        w.push(&ramp(480_000)).expect("push");
        let mut c = Cursor::new(w.finish(true));
        c.seek(5.0);
        assert_eq!(c.position(), 240_000);
        let mut out = [0.0; 4];
        assert_eq!(c.read(&mut out), 2);
        assert_eq!(out[0], 480_000.0);
        assert_eq!(c.position(), 240_002);
        c.seek(-1.0);
        assert_eq!(c.position(), 0);
        c.seek(99.0);
        assert_eq!(c.position(), 480_000);
        assert_eq!(c.read(&mut out), 0);
    }

    #[test]
    fn stopped_keeps_prefix() {
        let mut w = PcmWriter::new(44_100, 1);
        w.push(&[1.0; 10]).expect("push");
        let pcm = w.finish(false);
        assert!(pcm.is_stopped() && !pcm.is_complete());
        assert_eq!(pcm.frames_ready(), 0, "a stopped tail is not published");
    }
}
