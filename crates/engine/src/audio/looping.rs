// SPDX-License-Identifier: GPL-3.0-or-later
//! The chain's source: the song through a `LoopReader`, with a map from frames read (the
//! chain's `source_position()`, monotonic across wraps) back to song frames.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use slowdown_decode::Cursor;
use slowdown_dsp::{LoopReader, Seam, Source, SourceRead};
use slowdown_types::LoopRegion;

use super::rt::CursorSource;

/// Anchors kept: more than the wraps (≥ 50 ms apart) within the chain's look-ahead.
const ANCHORS: usize = 64;

/// The loop reader plus the read → song map. Every method is `rt-critical`.
#[derive(Debug)]
pub(crate) struct LoopSource {
    reader: LoopReader<CursorSource>,
    wraps: Arc<AtomicU64>,
    channels: usize,
    rate: u32,
    /// The loop in song frames, as the reader has it.
    region: Option<(u64, u64)>,
    /// Pre-roll frames, and whether each wrap goes to A − pre-roll.
    pre: (u64, bool),
    read: u64,
    /// Song frame the next frame read continues from, without a jump.
    song: u64,
    wrapped: u32,
    /// Where each run without a jump starts: (frames read, song frame, wraps so far).
    anchors: [(u64, u64, u32); ANCHORS],
    head: usize,
}

impl LoopSource {
    /// Allocates: call off the real-time threads.
    pub(crate) fn new(cursor: Cursor, rate: u32, channels: usize) -> Self {
        let reader = LoopReader::new(CursorSource(cursor, f64::from(rate)), rate, channels);
        Self {
            wraps: reader.wrap_counter(),
            reader,
            channels,
            rate,
            region: None,
            pre: (0, false),
            read: 0,
            song: 0,
            wrapped: 0,
            anchors: [(0, 0, 0); ANCHORS],
            head: 0,
        }
    }

    pub(crate) fn seek(&mut self, frame: u64) {
        self.reader.seek(frame);
        self.anchor(frame);
    }

    pub(crate) fn set_loop(&mut self, region: Option<LoopRegion>, crossfade_ms: f64) {
        self.reader.set_crossfade_ms(crossfade_ms);
        self.reader.set_loop(region);
        let f = |t: slowdown_types::Time| t.to_sample_pos(self.rate).0;
        self.region = region.map(|r| (f(r.a()), f(r.b())));
    }

    /// Pre-roll in song seconds (clamped to 0–10 s, NaN ignored, as the reader does).
    pub(crate) fn set_pre_roll(&mut self, secs: f64, every_pass: bool) {
        self.reader.set_pre_roll(secs, every_pass);
        if !secs.is_nan() {
            let max = slowdown_dsp::loop_reader::MAX_PRE_ROLL_SECS;
            self.pre.0 = (secs.clamp(0.0, max) * f64::from(self.rate)).round() as u64;
        }
        self.pre.1 = every_pass;
    }

    /// Start the loop at A − pre-roll (`LoopReader::seek_loop_start`); `None` without one.
    pub(crate) fn seek_loop_start(&mut self) -> Option<u64> {
        let start = self.reader.seek_loop_start()?;
        self.anchor(start);
        Some(start)
    }

    fn anchor(&mut self, song: u64) {
        self.head = (self.head + 1) % ANCHORS;
        self.anchors[self.head] = (self.read, song, self.wrapped);
        self.song = song;
    }

    /// Wraps read so far.
    pub(crate) fn wrapped(&self) -> u32 {
        self.wrapped
    }

    /// Frames read before wrap `n`, i.e. where its jump is (the pass after it starts
    /// there, with any pre-roll): from the anchors once it is read, else predicted for
    /// the next one, if the reader is headed for B. Both are the jump: an anchor is set
    /// where reading goes on after it, and B − song frames are left before it. A read
    /// that ends inside the wrap crossfade counts the wrap before its anchor exists: the
    /// latest wrap is then still predicted.
    pub(crate) fn wrap_read(&self, n: u32) -> Option<u64> {
        if n <= self.wrapped {
            let at = self.anchors.iter().filter(|a| a.2 == n).map(|a| a.0).min();
            if at.is_some() || n < self.wrapped {
                return at;
            }
        }
        let next = self.wrapped + u32::from(self.anchored(self.wrapped));
        let (_, b) = self.region.filter(|_| n == next)?;
        // A counted wrap without its anchor may have read up to B exactly.
        let ahead = self.song < b || (n == self.wrapped && self.song == b);
        ahead.then(|| self.read + (b - self.song))
    }

    /// Whether wrap `n` (0: none) has its anchor yet.
    fn anchored(&self, n: u32) -> bool {
        n == 0 || self.anchors.iter().any(|a| a.2 == n)
    }

    /// The song frame and wrap count for `read` frames read (fractional), and the read
    /// count of the next jump after it, if any.
    pub(crate) fn map(&self, read: f64) -> (f64, u32, Option<f64>) {
        let at = |k: usize| self.anchors[(self.head + ANCHORS - k) % ANCHORS];
        let k = (0..ANCHORS - 1)
            .find(|&k| at(k).0 as f64 <= read)
            .unwrap_or(ANCHORS - 1);
        let (a, next) = (at(k), k.checked_sub(1).map(|j| at(j).0 as f64));
        (a.1 as f64 + read - a.0 as f64, a.2, next)
    }
}

impl Source for LoopSource {
    fn read(&mut self, out: &mut [f32]) -> SourceRead {
        let ch = self.channels;
        let want = out.len() / ch;
        let mut done = 0;
        let mut last = SourceRead::NotReady;
        while done < want {
            // At most one wrap per read: a pass is B − A frames.
            let max = self
                .region
                .map_or(want, |(a, b)| (b.saturating_sub(a) / 2).max(1) as usize);
            let k = (want - done).min(max);
            let (p0, w0) = (self.reader.position(), self.wraps.load(Ordering::Acquire));
            last = self.reader.read(&mut out[done * ch..(done + k) * ch]);
            let SourceRead::Frames(n) = last else { break };
            let p1 = self.reader.position();
            // After a wrap, reading went on at A once the crossfade frames (which carry
            // on toward B here) were out; else at p0 once a crossfade under way was out.
            // With pre-roll every pass, at A − pre-roll.
            let wrapped = self.wraps.load(Ordering::Acquire) != w0;
            let from = match (wrapped, self.region, self.pre) {
                (true, Some((a, _)), (pre, true)) => a.saturating_sub(pre),
                (true, Some((a, _)), _) => a,
                _ => p0,
            };
            self.wrapped = self.wrapped.wrapping_add(u32::from(wrapped));
            let tail = (p1.saturating_sub(from)).min(n as u64);
            let head = n as u64 - tail;
            if tail > 0 && self.song + head != from {
                self.read += head;
                self.anchor(from);
                self.read += tail;
            } else {
                self.read += n as u64;
            }
            self.song = if tail > 0 { p1 } else { self.song + n as u64 };
            done += n;
        }
        if done > 0 {
            SourceRead::Frames(done)
        } else {
            last
        }
    }

    /// Forwarded, or the chain never sees the reader's wraps and loop starts (gaps and
    /// count-ins would be lost).
    fn take_seam(&mut self) -> Option<Seam> {
        self.reader.take_seam()
    }
}
