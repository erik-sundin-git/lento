// SPDX-License-Identifier: GPL-3.0-or-later
//! Min/max peak pyramid and the column query (toolkit-free core).
//!
//! Level 0 buckets hold 64 frames; each level up is 4x coarser, until a level has at most
//! 1024 buckets. Each bucket stores `(min, max)` as two i16 packed into one `AtomicU32`,
//! so a background thread can fill the pyramid while the GUI reads it without locks: a
//! bucket is published by `valid_frames` (Release/Acquire).

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

pub const BASE: usize = 64;
pub const FACTOR: usize = 4;

/// Random-access PCM source (the decoded song; here a synthetic signal).
pub trait Source: Send + Sync {
    fn frames(&self) -> u64;
    fn channels(&self) -> usize;
    fn sample(&self, ch: usize, frame: u64) -> f32;
}

#[derive(Debug)]
pub struct Pyramid {
    pub frames: u64,
    pub channels: usize,
    /// `levels[l][ch][bucket]`
    levels: Vec<Vec<Vec<AtomicU32>>>,
    valid_frames: AtomicU64,
}

#[inline]
fn q(x: f32) -> i16 {
    (x.clamp(-1.0, 1.0) * 32767.0) as i16
}
#[inline]
fn pack(mn: i16, mx: i16) -> u32 {
    ((mn as u16 as u32) << 16) | mx as u16 as u32
}
#[inline]
fn unpack(v: u32) -> (i16, i16) {
    ((v >> 16) as u16 as i16, v as u16 as i16)
}
/// Packed value of an empty bucket (min > max).
const EMPTY: u32 = ((i16::MAX as u16 as u32) << 16) | (i16::MIN as u16 as u32);

impl Pyramid {
    pub fn new(frames: u64, channels: usize) -> Self {
        let mut levels = Vec::new();
        let mut bucket = BASE as u64;
        loop {
            let n = frames.div_ceil(bucket) as usize;
            levels.push(
                (0..channels)
                    .map(|_| (0..n).map(|_| AtomicU32::new(EMPTY)).collect())
                    .collect(),
            );
            if n <= 1024 {
                break;
            }
            bucket *= FACTOR as u64;
        }
        Self {
            frames,
            channels,
            levels,
            valid_frames: AtomicU64::new(0),
        }
    }

    pub fn levels(&self) -> usize {
        self.levels.len()
    }
    pub fn bucket_frames(level: usize) -> u64 {
        (BASE * FACTOR.pow(level as u32)) as u64
    }
    pub fn valid_frames(&self) -> u64 {
        self.valid_frames.load(Ordering::Acquire)
    }
    pub fn bytes(&self) -> usize {
        self.levels
            .iter()
            .map(|l| l.iter().map(|c| c.len() * 4).sum::<usize>())
            .sum()
    }

    /// Fold `pcm` (interleaved, starting at `start`, which must be a multiple of BASE) into
    /// the pyramid and publish it.
    pub fn push(&self, start: u64, pcm: &[f32]) {
        let ch = self.channels;
        let n = (pcm.len() / ch) as u64;
        debug_assert_eq!(start % BASE as u64, 0);
        for c in 0..ch {
            let l0 = &self.levels[0][c];
            for (bi, chunk) in pcm.chunks(BASE * ch).enumerate() {
                let (mut mn, mut mx) = (f32::MAX, f32::MIN);
                for f in chunk.chunks_exact(ch) {
                    mn = mn.min(f[c]);
                    mx = mx.max(f[c]);
                }
                l0[(start / BASE as u64) as usize + bi]
                    .store(pack(q(mn), q(mx)), Ordering::Relaxed);
            }
            // Propagate upwards over the touched range.
            let (mut lo, mut hi) = (start / BASE as u64, (start + n).div_ceil(BASE as u64));
            for l in 1..self.levels.len() {
                lo /= FACTOR as u64;
                hi = hi.div_ceil(FACTOR as u64);
                let (below, this) = (&self.levels[l - 1][c], &self.levels[l][c]);
                for b in lo..hi.min(this.len() as u64) {
                    let (mut mn, mut mx) = (i16::MAX, i16::MIN);
                    let s = b as usize * FACTOR;
                    for v in &below[s..(s + FACTOR).min(below.len())] {
                        let (a, z) = unpack(v.load(Ordering::Relaxed));
                        mn = mn.min(a);
                        mx = mx.max(z);
                    }
                    this[b as usize].store(pack(mn, mx), Ordering::Relaxed);
                }
            }
        }
        self.valid_frames
            .store((start + n).min(self.frames), Ordering::Release);
    }

    /// Fill `out[i] = (min, max)` for `out.len()` columns spanning frames `[start, end)` of
    /// channel `ch`. Column `i` covers `[start + i*spp, start + (i+1)*spp)` with exact
    /// fractional boundaries. Columns not yet decoded (or outside the song) get `None`.
    /// Below BASE frames per column it reads raw PCM from `src`.
    pub fn columns(
        &self,
        src: &dyn Source,
        ch: usize,
        start: f64,
        end: f64,
        out: &mut [Option<(f32, f32)>],
    ) {
        let width = out.len();
        if width == 0 {
            return;
        }
        let spp = (end - start) / width as f64;
        let valid = self.valid_frames() as f64;
        // Coarsest level whose bucket is no larger than spp.
        let mut level = None;
        for l in (0..self.levels.len()).rev() {
            if Self::bucket_frames(l) as f64 <= spp {
                level = Some(l);
                break;
            }
        }
        for (i, o) in out.iter_mut().enumerate() {
            let c0 = (start + i as f64 * spp).max(0.0);
            let c1 = (start + (i + 1) as f64 * spp).min(valid);
            if c1 <= c0 {
                *o = None;
                continue;
            }
            *o = match level {
                Some(l) => {
                    let bf = Self::bucket_frames(l) as f64;
                    let lv = &self.levels[l][ch];
                    let b0 = (c0 / bf).floor() as usize;
                    let b1 = ((c1 / bf).ceil() as usize).min(lv.len()).max(b0 + 1);
                    let (mut mn, mut mx) = (i16::MAX, i16::MIN);
                    for v in &lv[b0..b1] {
                        let (a, z) = unpack(v.load(Ordering::Relaxed));
                        mn = mn.min(a);
                        mx = mx.max(z);
                    }
                    Some((mn as f32 / 32767.0, mx as f32 / 32767.0))
                }
                None => {
                    let f0 = c0.floor() as u64;
                    let f1 = (c1.ceil() as u64).max(f0 + 1);
                    let (mut mn, mut mx) = (f32::MAX, f32::MIN);
                    for f in f0..f1 {
                        let s = src.sample(ch, f);
                        mn = mn.min(s);
                        mx = mx.max(s);
                    }
                    Some((mn, mx))
                }
            };
        }
    }
}

/// Deterministic synthetic test song: chords with a slow amplitude envelope, beats and
/// hashed noise, computable at any frame index (so no 230 MB PCM buffer is needed).
#[derive(Debug, Clone, Copy)]
pub struct Synth {
    pub rate: u32,
    pub frames: u64,
}

impl Synth {
    pub fn ten_minutes() -> Self {
        Self {
            rate: 48_000,
            frames: 48_000 * 600,
        }
    }
}

impl Source for Synth {
    fn frames(&self) -> u64 {
        self.frames
    }
    fn channels(&self) -> usize {
        2
    }
    fn sample(&self, ch: usize, i: u64) -> f32 {
        let t = i as f32 / self.rate as f32;
        let tau = std::f32::consts::TAU;
        let env = 0.35 + 0.3 * (tau * t / 37.0).sin().abs();
        let beat = (-((t * 2.0).fract()) * 12.0).exp(); // 120 bpm decays
        let f = if ch == 0 { 220.0 } else { 221.5 };
        let tone = (tau * f * t).sin() * 0.5 + (tau * f * 1.5 * t).sin() * 0.3;
        let mut h = i.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (ch as u64 * 0xD1B5_4A32_D192_ED03);
        h ^= h >> 29;
        let noise = (h as u32 as f32 / u32::MAX as f32) * 2.0 - 1.0;
        (env * tone + 0.4 * beat * noise).clamp(-1.0, 1.0)
    }
}

/// Fully decoded PCM in memory (what the app holds, per PLAN.md §2 "Buffering").
#[derive(Debug)]
pub struct Pcm {
    pub channels: usize,
    pub data: Vec<f32>,
}

impl Pcm {
    pub fn render(src: &dyn Source) -> Self {
        let ch = src.channels();
        let mut data = Vec::with_capacity(src.frames() as usize * ch);
        for f in 0..src.frames() {
            for c in 0..ch {
                data.push(src.sample(c, f));
            }
        }
        Self { channels: ch, data }
    }
}

impl Source for Pcm {
    fn frames(&self) -> u64 {
        (self.data.len() / self.channels) as u64
    }
    fn channels(&self) -> usize {
        self.channels
    }
    #[inline]
    fn sample(&self, ch: usize, frame: u64) -> f32 {
        self.data[frame as usize * self.channels + ch]
    }
}

/// Build the pyramid in 1 s chunks (as a decoder would deliver them).
pub fn build_progressively(py: &Pyramid, src: &dyn Source, chunk_frames: usize) {
    let ch = src.channels();
    let mut buf = vec![0f32; chunk_frames * ch];
    let mut start = 0u64;
    while start < src.frames() {
        let n = (chunk_frames as u64).min(src.frames() - start) as usize;
        for f in 0..n {
            for c in 0..ch {
                buf[f * ch + c] = src.sample(c, start + f as u64);
            }
        }
        py.push(start, &buf[..n * ch]);
        start += n as u64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_match_brute_force() {
        let s = Synth {
            rate: 48_000,
            frames: 48_000 * 7 + 123,
        };
        let py = Pyramid::new(s.frames, 2);
        build_progressively(&py, &s, 48_000);
        assert_eq!(py.valid_frames(), s.frames);
        for &(a, b, w) in &[
            (0.0, s.frames as f64, 300usize),
            (1000.5, 90_000.25, 97),
            (5.0, 2000.0, 50),
        ] {
            let mut out = vec![None; w];
            py.columns(&s, 1, a, b, &mut out);
            let spp = (b - a) / w as f64;
            for (i, o) in out.iter().enumerate() {
                let (mn, mx) = o.expect("decoded");
                let f0 = (a + i as f64 * spp) as u64;
                let f1 = ((a + (i + 1) as f64 * spp) as u64).min(s.frames);
                let (mut bmn, mut bmx) = (f32::MAX, f32::MIN);
                for f in f0..f1 {
                    bmn = bmn.min(s.sample(1, f));
                    bmx = bmx.max(s.sample(1, f));
                }
                // Pyramid columns may be wider (bucket snapping) but must contain the truth.
                assert!(
                    mn <= bmn + 1e-4 && mx >= bmx - 1e-4,
                    "col {i}: {mn},{mx} vs {bmn},{bmx}"
                );
            }
        }
    }
}
