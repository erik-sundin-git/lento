// SPDX-License-Identifier: GPL-3.0-or-later
//! The loop reader: plays an A-B loop of a seekable source, before the stretcher (CLAUDE.md
//! rule 4; SPEC-LOOP-001 AC5, SPEC-LOOP-002, SPEC-LOOP-003 AC4). At each wrap the X frames
//! before B are crossfaded (equal power) with the X frames leading into A, then reading
//! goes on at A: A plays at full level (a beat on A is untouched), audio after B is never
//! heard and a pass is exactly B − A frames. A lead-in before the song start is silence. The
//! stretcher sees one continuous stream and is never reset. Pre-roll (SPEC-LOOP-010): the
//! first pass starts at A − pre-roll ([`LoopReader::seek_loop_start`]); with "every pass"
//! each wrap goes there instead of A, crossfading into it the same way.

use std::f32::consts::FRAC_PI_2;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use lento_types::{LoopRegion, Time};

use crate::chain::{Seam, Source, SourceRead};

/// Default wrap crossfade (SPEC-LOOP-002 AC1).
pub const LOOP_XFADE_MS: f64 = 10.0;
/// Allowed crossfade setting.
pub const LOOP_XFADE_RANGE_MS: (f64, f64) = (5.0, 20.0);
/// Longest pre-roll (SPEC-LOOP-010 AC1), seconds.
pub const MAX_PRE_ROLL_SECS: f64 = 10.0;

/// A [`Source`] that can jump: what the loop reader reads from.
pub trait SeekSource: Source {
    /// `rt-critical`. Continue reading at song frame `frame`. Must not block, allocate or lock.
    fn seek(&mut self, frame: u64);
}

/// Plays `inner` with an optional loop region. All setters are `rt-critical` (no
/// allocation, locks or panics): call them on the DSP thread, e.g. through
/// [`Chain::source_mut`](crate::Chain::source_mut), as commands arrive.
#[derive(Debug)]
pub struct LoopReader<R> {
    inner: R,
    rate: u32,
    channels: usize,
    /// Song frame of the next frame read.
    pos: u64,
    /// Loop region [A, B) in song frames.
    region: Option<(u64, u64)>,
    /// The playhead is headed for B (or inside the loop): reaching B wraps.
    armed: bool,
    xfade_ms: f64,
    /// Pre-roll in frames, and whether every wrap goes to A − pre-roll.
    pre: u64,
    pre_every: bool,
    wraps: Arc<AtomicU64>,
    /// Interleaved tail (first `max_x` frames) and lead-in; the mixed result is the tail.
    buf: Vec<f32>,
    max_x: usize,
    /// Mixed crossfade frames still to hand out: `buf[xf_at..xf_len]`.
    xf_at: usize,
    xf_len: usize,
    /// Frames handed out so far, and wraps not yet taken (oldest first; full drops oldest).
    emitted: u64,
    seams: [Seam; crate::gap::SEAMS],
    seams_head: usize,
    seams_len: usize,
}

impl<R: SeekSource> LoopReader<R> {
    /// A reader at song frame 0 with no loop. Allocates: call it off the real-time thread.
    /// Panics if `channels` is 0.
    pub fn new(inner: R, sample_rate: u32, channels: usize) -> Self {
        assert!(channels > 0, "LoopReader needs at least one channel");
        let max_x = frames(LOOP_XFADE_RANGE_MS.1 / 1000.0, sample_rate).max(1) as usize;
        Self {
            inner,
            rate: sample_rate,
            channels,
            pos: 0,
            region: None,
            armed: false,
            xfade_ms: LOOP_XFADE_MS,
            pre: 0,
            pre_every: false,
            wraps: Arc::new(AtomicU64::new(0)),
            buf: vec![0.0; 2 * max_x * channels],
            max_x,
            xf_at: 0,
            xf_len: 0,
            emitted: 0,
            seams: [Seam::default(); crate::gap::SEAMS],
            seams_head: 0,
            seams_len: 0,
        }
    }

    /// The source it reads, e.g. a [`StemMix`](crate::StemMix) to read its mix settings.
    pub fn inner(&self) -> &R {
        &self.inner
    }

    /// `rt-critical`. The source it reads, for that source's own rt-safe setters (e.g. the
    /// [`StemMix`](crate::StemMix) gains through `chain.source_mut().inner_mut()`). Never
    /// seek or read it through this: the reader's position and crossfade would not follow.
    pub fn inner_mut(&mut self) -> &mut R {
        &mut self.inner
    }

    /// `rt-critical`. Jump to song frame `frame` (no crossfade: use it where the output
    /// fades or starts anyway). The loop wraps there if `frame` is before B.
    pub fn seek(&mut self, frame: u64) {
        self.pos = frame;
        self.inner.seek(frame);
        (self.xf_at, self.xf_len) = (0, 0);
        self.armed = self.region.is_some_and(|(_, b)| frame < b);
    }

    /// `rt-critical`. Set or clear (`None`) the loop. The next wrap goes to the new A. A
    /// new B ahead of the playhead ends the current pass; a B now behind it (or within one
    /// crossfade) wraps at once if the playhead was inside the loop (SPEC-LOOP-003 AC4).
    /// A loop wholly behind a playhead outside the loop is not entered (SPEC-LOOP-001 AC5).
    /// A crossfade under way always finishes, into the old A (also after `None`).
    pub fn set_loop(&mut self, region: Option<LoopRegion>) {
        let f = |t: Time| t.to_sample_pos(self.rate).0;
        let new = region.map(|r| (f(r.a()), f(r.b())));
        let inside = self.armed
            && self
                .region
                .is_some_and(|(a, _)| self.pos >= a.saturating_sub(self.pre));
        self.armed = new.is_some_and(|(_, b)| self.pos < b || inside);
        self.region = new;
    }

    /// `rt-critical`. Wrap crossfade length in ms, clamped to 5–20; NaN is ignored.
    pub fn set_crossfade_ms(&mut self, ms: f64) {
        if !ms.is_nan() {
            self.xfade_ms = ms.clamp(LOOP_XFADE_RANGE_MS.0, LOOP_XFADE_RANGE_MS.1);
        }
    }

    /// `rt-critical`. Pre-roll in seconds of the original song, clamped to 0–10 s (NaN is
    /// ignored); with `every_pass`, each wrap goes to A − pre-roll instead of A, from the
    /// next wrap. Pre-roll frames do not count as a wrap or a pass (SPEC-LOOP-010 AC3).
    pub fn set_pre_roll(&mut self, secs: f64, every_pass: bool) {
        if !secs.is_nan() {
            self.pre = frames(secs.clamp(0.0, MAX_PRE_ROLL_SECS), self.rate);
        }
        self.pre_every = every_pass;
    }

    /// `rt-critical`. Start the loop: seek to A − pre-roll (clamped to the song start) and
    /// return that frame; `None` (nothing changed) without a loop (SPEC-LOOP-010 AC2).
    pub fn seek_loop_start(&mut self) -> Option<u64> {
        let (a, _) = self.region?;
        let start = a.saturating_sub(self.pre);
        self.seek(start);
        self.push_seam(0, self.emitted + a - start, true);
        Some(start)
    }

    /// The number of wraps so far, shared lock-free with other threads (the engine turns it
    /// into "loop wrapped" events). Clone the `Arc` off the real-time thread.
    pub fn wrap_counter(&self) -> Arc<AtomicU64> {
        Arc::clone(&self.wraps)
    }

    /// Song frame of the next frame this reader hands out, ignoring a crossfade under way.
    pub fn position(&self) -> u64 {
        self.pos
    }

    /// Crossfade frames for loop [a, b): the setting, at most a quarter of the loop.
    fn xfade_len(&self, a: u64, b: u64) -> usize {
        let x = frames(self.xfade_ms / 1000.0, self.rate).min(b.saturating_sub(a) / 4);
        (x as usize).clamp(1, self.max_x)
    }

    /// `rt-critical`. Report a seam whose crossfade of `x` frames starts at the next frame
    /// handed out; A plays at stream frame `a`. Full: the oldest is dropped.
    fn push_seam(&mut self, x: u64, a: u64, start: bool) {
        let n = self.seams.len();
        if self.seams_len == n {
            (self.seams_head, self.seams_len) = ((self.seams_head + 1) % n, n - 1);
        }
        let (at, resume) = (self.emitted, self.emitted + x);
        self.seams[(self.seams_head + self.seams_len) % n] = Seam {
            at,
            resume,
            a,
            start,
        };
        self.seams_len += 1;
    }

    /// `rt-critical`. Crossfade the next `x` frames at the playhead into the lead-in of A
    /// (or A − pre-roll with "every pass") and jump there. False (nothing changed) if the
    /// source is not ready.
    fn wrap(&mut self, a: u64, x: usize) -> bool {
        let (song_a, a) = (
            a,
            if self.pre_every {
                a.saturating_sub(self.pre)
            } else {
                a
            },
        );
        let ch = self.channels;
        let skip = (x as u64).saturating_sub(a) as usize;
        let (tail, lead) = self.buf.split_at_mut(self.max_x * ch);
        lead[..skip * ch].fill(0.0);
        let ok = fill(&mut self.inner, &mut tail[..x * ch], ch) && {
            self.inner.seek(a + skip as u64 - x as u64);
            fill(&mut self.inner, &mut lead[skip * ch..x * ch], ch)
        };
        if !ok {
            self.inner.seek(self.pos);
            return false;
        }
        for i in 0..x {
            let (g_in, g_out) = ((i as f32 + 0.5) / x as f32 * FRAC_PI_2).sin_cos();
            for c in i * ch..(i + 1) * ch {
                tail[c] = tail[c] * g_out + lead[c] * g_in;
            }
        }
        (self.xf_at, self.xf_len, self.pos) = (0, x, a);
        self.wraps.fetch_add(1, Ordering::Release);
        let resume = self.emitted + x as u64;
        self.push_seam(x as u64, resume + song_a - a, false);
        true
    }
}

impl<R: SeekSource> Source for LoopReader<R> {
    /// `rt-critical`.
    fn read(&mut self, out: &mut [f32]) -> SourceRead {
        let ch = self.channels;
        let want = out.len() / ch;
        let mut done = 0;
        while done < want {
            if self.xf_at < self.xf_len {
                let k = (self.xf_len - self.xf_at).min(want - done);
                out[done * ch..(done + k) * ch]
                    .copy_from_slice(&self.buf[self.xf_at * ch..(self.xf_at + k) * ch]);
                (self.xf_at, done) = (self.xf_at + k, done + k);
                self.emitted += k as u64;
                continue;
            }
            let mut k = want - done;
            let mut wrap_at = None;
            if let Some((a, b)) = self.region.filter(|_| self.armed) {
                let x = self.xfade_len(a, b);
                let start = b.saturating_sub(x as u64);
                if self.pos >= start {
                    match self.wrap(a, x) {
                        true => continue,
                        false => break,
                    }
                }
                k = k.min((start - self.pos).min(usize::MAX as u64) as usize);
                wrap_at = Some((a, x));
            }
            match self.inner.read(&mut out[done * ch..(done + k) * ch]) {
                SourceRead::Frames(n) if n > 0 => {
                    let n = n.min(k);
                    self.pos += n as u64;
                    self.emitted += n as u64;
                    done += n;
                }
                // The song ended before B (B past a short decode): wrap from here.
                SourceRead::End if wrap_at.is_some_and(|(a, x)| self.wrap(a, x)) => {}
                SourceRead::End if wrap_at.is_none() && done == 0 => return SourceRead::End,
                _ => break,
            }
        }
        if done == 0 {
            SourceRead::NotReady
        } else {
            SourceRead::Frames(done)
        }
    }

    /// `rt-critical`. Each wrap: `at` is the stream frame of the first crossfade frame.
    fn take_seam(&mut self) -> Option<Seam> {
        if self.seams_len == 0 {
            return None;
        }
        let s = self.seams[self.seams_head];
        self.seams_head = (self.seams_head + 1) % self.seams.len();
        self.seams_len -= 1;
        Some(s)
    }
}

/// Seconds to frames, rounded.
fn frames(secs: f64, rate: u32) -> u64 {
    (secs * f64::from(rate)).round() as u64
}

/// `rt-critical`. Read exactly `buf.len()` samples; silence after the end. False if the
/// source is not ready.
fn fill<R: Source>(inner: &mut R, buf: &mut [f32], ch: usize) -> bool {
    let mut at = 0;
    while at < buf.len() {
        match inner.read(&mut buf[at..]) {
            SourceRead::Frames(n) if n > 0 => at += n * ch,
            SourceRead::End => {
                buf[at..].fill(0.0);
                return true;
            }
            _ => return false,
        }
    }
    true
}
