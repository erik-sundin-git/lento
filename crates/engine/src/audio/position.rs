// SPDX-License-Identifier: GPL-3.0-or-later
//! The playhead: what the listener hears now (`SPEC-PLAY-012`).
//!
//! The output callback knows which source frame each output frame came from (a short
//! [`History`]) and, from the stream timestamps, which output frame is at the DAC. Once
//! per callback it publishes a [`Stamp`] in a [`StampCell`] (a seqlock over atomics);
//! the control thread extrapolates it to "now" with [`Stamp::frame_at`].

use std::sync::atomic::{AtomicU64, Ordering, fence};

/// The playhead as of one callback.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Stamp {
    /// Source frame heard at `callback_ns`.
    pub source_frame: f64,
    /// Source frames per output frame from there (0 while holding).
    pub step: f64,
    /// Output frames from `callback_ns` that continue the same run without a jump.
    pub run: f64,
    /// Stream clock of the callback.
    pub callback_ns: u64,
    /// Stream clock when the callback's first frame reaches the DAC.
    pub playback_ns: u64,
    /// The chain generation heard; 0 when nothing known is heard yet.
    pub generation: u32,
    /// True when the song's end has been heard.
    pub ended: bool,
    /// Loop wraps heard in this generation, modulo 2^31.
    pub wraps: u32,
}

impl Stamp {
    /// The source frame heard at `now_ns` on the stream clock (`rate` output frames per
    /// second). Extrapolates no further than the run.
    pub(crate) fn frame_at(&self, now_ns: u64, rate: f64) -> f64 {
        let dt = now_ns.saturating_sub(self.callback_ns) as f64 * rate / 1e9;
        self.source_frame + dt.min(self.run).max(0.0) * self.step
    }
}

/// The wrap count bits a [`StampCell`] keeps.
pub(crate) const WRAPS_MASK: u32 = 0x7fff_ffff;

/// One [`Stamp`], written by the callback and read by the control thread without locks.
#[derive(Debug, Default)]
pub(crate) struct StampCell {
    seq: AtomicU64,
    fields: [AtomicU64; 6],
}

impl StampCell {
    /// Publish `s`. One writer only (the callback). `rt-critical`.
    pub(crate) fn store(&self, s: &Stamp) {
        let r = Ordering::Relaxed;
        let seq = self.seq.load(r);
        self.seq.store(seq.wrapping_add(1), r);
        fence(Ordering::Release);
        // 32 bits of generation, the end flag, 31 bits of wraps (they wrap around).
        let wraps = u64::from(s.wraps & WRAPS_MASK);
        let flags = u64::from(s.generation) | u64::from(s.ended) << 32 | wraps << 33;
        let values = [
            s.source_frame.to_bits(),
            s.step.to_bits(),
            s.run.to_bits(),
            s.callback_ns,
            s.playback_ns,
            flags,
        ];
        for (cell, v) in self.fields.iter().zip(values) {
            cell.store(v, r);
        }
        self.seq.store(seq.wrapping_add(2), Ordering::Release);
    }

    /// The latest stamp, or `None` if `attempts` tries each overlapped a store.
    pub(crate) fn load(&self, attempts: u32) -> Option<Stamp> {
        let r = Ordering::Relaxed;
        for _ in 0..attempts {
            let before = self.seq.load(Ordering::Acquire);
            if before % 2 == 1 {
                std::hint::spin_loop();
                continue;
            }
            let v: [u64; 6] = std::array::from_fn(|i| self.fields[i].load(r));
            fence(Ordering::Acquire);
            if self.seq.load(r) != before {
                continue;
            }
            return Some(Stamp {
                source_frame: f64::from_bits(v[0]),
                step: f64::from_bits(v[1]),
                run: f64::from_bits(v[2]),
                callback_ns: v[3],
                playback_ns: v[4],
                generation: v[5] as u32,
                ended: (v[5] >> 32) & 1 != 0,
                wraps: (v[5] >> 33) as u32,
            });
        }
        None
    }
}

/// A run of output frames with one source mapping.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct Segment {
    /// First output frame (the callback's own frame counter).
    pub out: u64,
    pub len: u64,
    /// Source frame of the first frame, and source frames per output frame.
    pub src: f64,
    pub step: f64,
    pub generation: u32,
    /// Silence after the song's end.
    pub ended: bool,
    pub wraps: u32,
}

impl Segment {
    fn src_end(&self) -> f64 {
        self.src + self.len as f64 * self.step
    }

    /// True if `next` carries on where this one ends, with no jump in source time.
    fn continues(&self, next: &Segment) -> bool {
        next.generation == self.generation
            && next.ended == self.ended
            && (next.step > 0.0) == (self.step > 0.0)
            && (next.src - self.src_end()).abs() < 1.0
    }
}

/// How many segments the callback remembers: enough for well over a second of output
/// (latency plus one buffer is what is needed).
pub(crate) const HISTORY: usize = 64;

/// The recent output frames and their source frames. Fixed size, no allocation.
#[derive(Debug)]
pub(crate) struct History {
    segs: [Segment; HISTORY],
    /// Index of the newest segment, and how many are valid.
    head: usize,
    count: usize,
}

impl Default for History {
    fn default() -> Self {
        Self {
            segs: [Segment::default(); HISTORY],
            head: 0,
            count: 0,
        }
    }
}

impl History {
    /// The `k`-th newest segment (0 = newest).
    fn back(&self, k: usize) -> Option<&Segment> {
        (k < self.count).then(|| &self.segs[(self.head + HISTORY - k) % HISTORY])
    }

    /// Append `s`, merging it into the newest segment when it continues it exactly.
    /// `rt-critical`.
    pub(crate) fn push(&mut self, s: Segment) {
        if s.len == 0 {
            return;
        }
        if let Some(last) = self.count.checked_sub(1).map(|_| self.head) {
            let n = &mut self.segs[last];
            let exact = (n.step - s.step).abs() < 1e-12 && (s.src - n.src_end()).abs() < 1e-6;
            if n.out + n.len == s.out && n.generation == s.generation && n.ended == s.ended && exact
            {
                n.len += s.len;
                return;
            }
        }
        self.head = (self.head + 1) % HISTORY;
        self.segs[self.head] = s;
        self.count = (self.count + 1).min(HISTORY);
    }

    /// The stamp for output frame `f` (fractional), or `None` if it is older than the
    /// history (nothing of ours heard yet). `rt-critical`.
    pub(crate) fn stamp_at(&self, f: f64) -> Option<Stamp> {
        let k = (0..self.count).find(|&k| self.back(k).is_some_and(|s| s.out as f64 <= f))?;
        let seg = self.back(k)?;
        let into = f - seg.out as f64;
        let mut run = seg.len as f64 - into;
        let mut prev = seg;
        for j in (0..k).rev() {
            let Some(next) = self.back(j) else { break };
            if !prev.continues(next) {
                break;
            }
            run += next.len as f64;
            prev = next;
        }
        Some(Stamp {
            source_frame: seg.src + into * seg.step,
            step: seg.step,
            run: run.max(0.0),
            generation: seg.generation,
            ended: seg.ended,
            wraps: seg.wraps,
            ..Stamp::default()
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn seg(out: u64, len: u64, src: f64, step: f64, generation: u32) -> Segment {
        Segment {
            out,
            len,
            src,
            step,
            generation,
            ended: false,
            wraps: 0,
        }
    }

    #[test]
    fn history_maps_frames_and_runs() {
        let mut h = History::default();
        assert_eq!(h.stamp_at(0.0), None);
        h.push(seg(0, 100, 1000.0, 0.5, 1));
        h.push(seg(100, 100, 1050.0, 0.5, 1)); // merges
        assert_eq!(h.count, 1);
        h.push(seg(200, 50, 1100.0, 0.7, 1)); // continues, new step
        h.push(seg(250, 50, 0.0, 1.0, 2)); // a seek: new generation
        let s = h.stamp_at(150.0).unwrap();
        assert_eq!((s.source_frame, s.step, s.run), (1075.0, 0.5, 100.0));
        assert_eq!(h.stamp_at(260.0).unwrap().generation, 2);
        assert_eq!(h.stamp_at(-1.0), None);
    }

    #[test]
    fn history_wraps_without_growing() {
        let mut h = History::default();
        for i in 0..(3 * HISTORY as u64) {
            h.push(seg(i * 10, 10, (i * 1000) as f64, 1.0, 1));
        }
        assert_eq!(h.count, HISTORY);
        let last = 3 * HISTORY as u64 - 1;
        assert_eq!(
            h.stamp_at((last * 10) as f64).unwrap().source_frame,
            (last * 1000) as f64
        );
        assert_eq!(h.stamp_at(0.0), None);
    }

    #[test]
    fn stamp_round_trips_and_extrapolates_within_its_run() {
        let s = Stamp {
            source_frame: 4800.0,
            step: 0.5,
            run: 960.0,
            callback_ns: 1_000_000_000,
            playback_ns: 1_020_000_000,
            generation: 7,
            ended: true,
            wraps: 5,
        };
        let c = StampCell::default();
        c.store(&s);
        assert_eq!(c.load(1), Some(s));
        // The wrap count keeps 31 bits and never touches the generation or the end flag.
        let big = Stamp {
            generation: u32::MAX,
            ended: false,
            wraps: u32::MAX,
            ..s
        };
        c.store(&big);
        let got = c.load(1).unwrap();
        assert_eq!(
            (got.generation, got.ended, got.wraps),
            (u32::MAX, false, WRAPS_MASK)
        );
        // 10 ms later at 48 kHz: 480 output frames, 240 source frames.
        assert_eq!(s.frame_at(1_010_000_000, 48_000.0), 5040.0);
        // Never beyond the run, never before the stamp.
        assert_eq!(s.frame_at(2_000_000_000, 48_000.0), 5280.0);
        assert_eq!(s.frame_at(0, 48_000.0), 4800.0);
    }
}
