// SPDX-License-Identifier: GPL-3.0-or-later
//! Min/max peak pyramid for the waveform view (ADR 0004 §2).
//!
//! Level 0 buckets hold [`BASE_FRAMES`] frames; each level up is [`FACTOR`] times coarser,
//! until a level has at most [`TOP_BUCKETS`] buckets. A bucket is the `(min, max)` over all
//! channels, as two `i16` packed into one `AtomicU32`, so a pair can never be torn. One
//! writer fills the pyramid progressively while any number of readers query it without
//! locks; buckets are published by `valid_frames` (Release on write, Acquire on read).

use std::fmt;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// Frames per level-0 bucket.
pub const BASE_FRAMES: u64 = 64;
/// Each level's buckets are this many times wider than the level below.
pub const FACTOR: u64 = 4;
/// The top level has at most this many buckets.
pub const TOP_BUCKETS: usize = 1024;

const F: usize = FACTOR as usize;
const SCALE: f32 = 32767.0;
/// An unfilled bucket: min > max, so merging anything into it gives that thing.
const EMPTY: (i16, i16) = (i16::MAX, i16::MIN);

/// A progressively filled min/max mipmap of one song. See the module docs.
pub struct PeakPyramid {
    channels: usize,
    capacity: u64,
    /// All levels back to back; level `l` is `buckets[offsets[l]..offsets[l + 1]]`.
    buckets: Box<[AtomicU32]>,
    offsets: Box<[usize]>,
    valid: AtomicU64,
}

impl fmt::Debug for PeakPyramid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PeakPyramid")
            .field("channels", &self.channels)
            .field("capacity_frames", &self.capacity)
            .field("levels", &self.levels())
            .field("valid_frames", &self.valid_frames())
            .finish()
    }
}

impl PeakPyramid {
    /// Allocates every level for `total_frames_hint` frames (the only allocation). Frames
    /// past the hint are ignored by [`fill`](Self::fill), so pass an upper bound when the
    /// exact length is unknown.
    pub fn new(channels: usize, total_frames_hint: u64) -> Self {
        let mut offsets = vec![0usize];
        let mut n = total_frames_hint.div_ceil(BASE_FRAMES) as usize;
        let mut total = 0;
        loop {
            total += n;
            offsets.push(total);
            if n <= TOP_BUCKETS {
                break;
            }
            n = n.div_ceil(F);
        }
        Self {
            channels,
            capacity: total_frames_hint,
            buckets: (0..total).map(|_| AtomicU32::new(pack(EMPTY))).collect(),
            offsets: offsets.into_boxed_slice(),
            valid: AtomicU64::new(0),
        }
    }

    /// Number of levels (at least 1).
    pub fn levels(&self) -> usize {
        self.offsets.len() - 1
    }

    /// Frames per bucket at `level`.
    pub fn bucket_frames(level: usize) -> u64 {
        BASE_FRAMES * FACTOR.pow(level as u32)
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    /// The `total_frames_hint` given to [`new`](Self::new).
    pub fn capacity_frames(&self) -> u64 {
        self.capacity
    }

    /// Frames `[0, valid_frames)` are filled and visible to readers.
    pub fn valid_frames(&self) -> u64 {
        self.valid.load(Ordering::Acquire)
    }

    /// Bytes used by the buckets of all levels.
    pub fn memory_bytes(&self) -> usize {
        self.buckets.len() * size_of::<AtomicU32>()
    }

    /// Folds interleaved frames starting at `start_frame` into every level, then publishes
    /// them, and returns how many frames were stored. Single writer only. Chunks may have
    /// any length and alignment but must be contiguous: a chunk starting past
    /// `valid_frames` (a gap) is rejected and returns 0. A trailing partial frame and frames
    /// past the capacity are dropped, so a return value below the chunk's frame count means
    /// the hint was too low (rebuild with the real length). NaN counts as 0 and ±inf clips
    /// to ±1. Refilling a frame merges (min/max), it does not overwrite.
    pub fn fill(&self, start_frame: u64, interleaved: &[f32]) -> u64 {
        let ch = self.channels;
        if ch == 0
            || start_frame >= self.capacity
            || start_frame > self.valid.load(Ordering::Relaxed)
        {
            return 0;
        }
        let frames = ((interleaved.len() / ch) as u64).min(self.capacity - start_frame);
        if frames == 0 {
            return 0;
        }
        let end = start_frame + frames;
        let level0 = self.level(0);
        let mut f = start_frame;
        while f < end {
            let b = f / BASE_FRAMES;
            let seg_end = ((b + 1) * BASE_FRAMES).min(end);
            let s = (f - start_frame) as usize * ch;
            let e = (seg_end - start_frame) as usize * ch;
            let (mut mn, mut mx) = (f32::INFINITY, f32::NEG_INFINITY);
            for &x in &interleaved[s..e] {
                let x = if x.is_nan() { 0.0 } else { x };
                mn = mn.min(x);
                mx = mx.max(x);
            }
            let cell = &level0[b as usize];
            let old = unpack(cell.load(Ordering::Relaxed));
            cell.store(
                pack(merge(old, (q_floor(mn), q_ceil(mx)))),
                Ordering::Relaxed,
            );
            f = seg_end;
        }
        // Recompute the touched parents level by level.
        let mut lo = (start_frame / BASE_FRAMES) as usize;
        let mut hi = end.div_ceil(BASE_FRAMES) as usize;
        for l in 1..self.levels() {
            lo /= F;
            hi = hi.div_ceil(F);
            let (below, this) = (self.level(l - 1), self.level(l));
            for (j, cell) in this[lo..hi].iter().enumerate() {
                let s = (lo + j) * F;
                let mm = below[s..(s + F).min(below.len())]
                    .iter()
                    .fold(EMPTY, |a, c| merge(a, unpack(c.load(Ordering::Relaxed))));
                cell.store(pack(mm), Ordering::Relaxed);
            }
        }
        if end > self.valid.load(Ordering::Relaxed) {
            self.valid.store(end, Ordering::Release);
        }
        frames
    }

    /// Writes `(min, max)` for `width` columns tiling frames `[start_frame, end_frame)` into
    /// `out[..width]` (`width` is capped at `out.len()`) and returns how many leading
    /// columns hold data. Column `i` covers `start + i·span/width .. start + (i+1)·span/width`
    /// (integer bounds, so the columns don't swim while zooming). Each column is the exact
    /// min/max over the level-0 buckets it touches, read as an exact decomposition: coarse
    /// aligned buckets in the middle, finer ones at the edges.
    /// Columns past `valid_frames` (unfilled or outside the song) get `(0.0, 0.0)`.
    /// Lock-free and allocation-free; callable from any thread.
    pub fn columns(
        &self,
        start_frame: u64,
        end_frame: u64,
        width: usize,
        out: &mut [(f32, f32)],
    ) -> usize {
        let width = width.min(out.len());
        let valid = self.valid.load(Ordering::Acquire);
        let span = end_frame.saturating_sub(start_frame);
        let mut filled = 0;
        // Column edges `start + i·span/width`, stepped exactly without a division per column.
        let w = width.max(1) as u64;
        let (step, frac) = (span / w, span % w);
        let (mut c1, mut rem) = (start_frame, 0);
        for o in &mut out[..width] {
            let c0 = c1;
            c1 += step;
            rem += frac;
            if rem >= w {
                c1 += 1;
                rem -= w;
            }
            if span == 0 || c0 >= valid {
                *o = (0.0, 0.0);
                continue;
            }
            let c1 = c1.min(valid);
            let b0 = (c0 / BASE_FRAMES) as usize;
            let b1 = (c1.div_ceil(BASE_FRAMES) as usize).max(b0 + 1);
            let (mn, mx) = self.range(b0, b1);
            *o = (mn as f32 / SCALE, mx as f32 / SCALE);
            filled += 1;
        }
        filled
    }

    /// Min/max over level-0 buckets `[lo, hi)`, using coarser buckets where aligned.
    fn range(&self, mut lo: usize, mut hi: usize) -> (i16, i16) {
        let mut acc = EMPTY;
        let read = |acc: (i16, i16), c: &AtomicU32| merge(acc, unpack(c.load(Ordering::Relaxed)));
        let top = self.levels() - 1;
        for l in 0..=top {
            let lv = self.level(l);
            // A short run is cheaper to fold than to split into edges and parents.
            if l == top || hi - lo <= 2 * F {
                return lv[lo..hi].iter().fold(acc, read);
            }
            // Fold the unaligned edges here; the aligned middle continues one level up.
            let (a, b) = (lo.next_multiple_of(F), hi / F * F);
            acc = lv[lo..a].iter().fold(acc, read);
            acc = lv[b..hi].iter().fold(acc, read);
            lo = a / F;
            hi = b / F;
        }
        acc
    }

    fn level(&self, l: usize) -> &[AtomicU32] {
        &self.buckets[self.offsets[l]..self.offsets[l + 1]]
    }
}

/// Quantise rounding outwards, so the stored pair always contains the true range.
fn q_floor(x: f32) -> i16 {
    (x.clamp(-1.0, 1.0) * SCALE).floor() as i16
}

fn q_ceil(x: f32) -> i16 {
    (x.clamp(-1.0, 1.0) * SCALE).ceil() as i16
}

fn merge(a: (i16, i16), b: (i16, i16)) -> (i16, i16) {
    (a.0.min(b.0), a.1.max(b.1))
}

fn pack((mn, mx): (i16, i16)) -> u32 {
    ((mn as u16 as u32) << 16) | mx as u16 as u32
}

fn unpack(v: u32) -> (i16, i16) {
    ((v >> 16) as u16 as i16, v as u16 as i16)
}
