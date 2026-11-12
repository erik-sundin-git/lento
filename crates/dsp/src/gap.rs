// SPDX-License-Identifier: GPL-3.0-or-later
//! The gap and count-in stage, after the stretcher and before volume and the limiter
//! (SPEC-LOOP-011, SPEC-LOOP-012, SPEC-LOOP-032). The loop reader reports each wrap as a
//! [`Seam`] in stream frames (frames it handed out); the chain stamps every output frame
//! with the stream frame it plays, so the stage finds the seam in *output* time behind the
//! stretcher's latency: the output fades out over [`GAP_FADE_MS`] up to the frame that
//! plays the seam, the lanes hold for the gap, then the next pass fades in over the wrap
//! crossfade, so A plays at full level exactly one gap later than without a gap. Count-in
//! clicks are generated here, so EQ and pitch never touch them.

use std::f64::consts::{PI, TAU};

use crate::chain::Seam;

/// Longest gap in seconds (SPEC-LOOP-011 AC1) and in beats (16 bars of 16, SPEC-LOOP-032).
pub const MAX_GAP_SECS: f64 = 10.0;
pub const MAX_GAP_BEATS: f64 = 256.0;
/// Most count-in beats (SPEC-LOOP-012 AC1).
pub const MAX_COUNT_IN: u8 = 8;
/// Fade-out before and fade-in after a gap (SPEC-LOOP-011 AC2).
pub const GAP_FADE_MS: f64 = 10.0;
/// Click: (accented, other) tone in Hz, amplitude, decay and length in ms.
const CLICK_HZ: (f64, f64) = (1760.0, 880.0);
const CLICK_AMP: f64 = 0.5;
const CLICK_DECAY_MS: f64 = 4.0;
const CLICK_MS: f64 = 25.0;
const SEAMS: usize = 64;

/// Gap length: seconds of output (not scaled by speed), or beats of the beat length set
/// with [`Chain::set_beat_secs`](crate::Chain::set_beat_secs).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GapLen {
    Seconds(f64),
    Beats(f64),
}

#[derive(Debug)]
pub(crate) struct Gap {
    rate: f64,
    fade: usize,
    len: GapLen,
    beat_secs: f64,
    count: u8,
    every: bool,
    seams: [Seam; SEAMS],
    head: usize,
    queued: usize,
    /// Silent output frames still to emit; fade-in frames still to apply.
    rest: usize,
    fade_in: usize,
    /// Output frames from the next chunk's first frame to the seam, while fading out.
    dist: Option<f64>,
    /// Count-in: first click (output frame), beat (output frames), number of clicks.
    clicks: (f64, f64, u8),
}

/// Raised cosine from 0 (t = 0) to 1 (t = 1).
fn rc(t: f64) -> f32 {
    (0.5 - 0.5 * (PI * t.clamp(0.0, 1.0)).cos()) as f32
}

impl Gap {
    pub(crate) fn new(rate: u32) -> Self {
        let rate = f64::from(rate);
        Self {
            rate,
            fade: (GAP_FADE_MS * rate / 1000.0).round().max(1.0) as usize,
            len: GapLen::Seconds(0.0),
            beat_secs: 0.0,
            count: 0,
            every: false,
            seams: [Seam::default(); SEAMS],
            head: 0,
            queued: 0,
            rest: 0,
            fade_in: 0,
            dist: None,
            clicks: (0.0, 0.0, 0),
        }
    }

    pub(crate) fn set_len(&mut self, len: GapLen) {
        self.len = match len {
            GapLen::Seconds(s) if !s.is_nan() => GapLen::Seconds(s.clamp(0.0, MAX_GAP_SECS)),
            GapLen::Beats(n) if !n.is_nan() => GapLen::Beats(n.clamp(0.0, MAX_GAP_BEATS)),
            _ => self.len,
        };
    }

    pub(crate) fn set_beat_secs(&mut self, secs: f64) {
        if secs.is_finite() {
            self.beat_secs = secs.max(0.0);
        }
    }

    pub(crate) fn set_count_in(&mut self, beats: u8, every_pass: bool) {
        (self.count, self.every) = (beats.min(MAX_COUNT_IN), every_pass);
    }

    /// `rt-critical`. Queue a wrap (oldest dropped when full).
    pub(crate) fn push(&mut self, s: Seam) {
        if self.queued == SEAMS {
            (self.head, self.queued) = ((self.head + 1) % SEAMS, SEAMS - 1);
        }
        self.seams[(self.head + self.queued) % SEAMS] = s;
        self.queued += 1;
    }

    /// Whether a wrap can start a gap (the chain then reads the source a little ahead).
    pub(crate) fn active(&self) -> bool {
        self.rest_len(1.0) > 0
    }

    pub(crate) fn resting(&self) -> usize {
        self.rest
    }

    pub(crate) fn fade_frames(&self) -> usize {
        self.fade
    }

    fn beat(&self, speed: f64) -> f64 {
        self.beat_secs * self.rate / speed
    }

    /// Gap frames at a wrap, lengthened to fit a count-in every pass (SPEC-LOOP-012 AC3).
    fn rest_len(&self, speed: f64) -> usize {
        let mut g = match self.len {
            GapLen::Seconds(s) => s * self.rate,
            GapLen::Beats(n) => n * self.beat(speed),
        };
        if self.every {
            g = g.max(f64::from(self.count) * self.beat(speed));
        }
        g.round() as usize
    }

    /// `rt-critical`. `n` beats of clicks from output frame `now`, then the stream goes on
    /// one beat after the last click (SPEC-LOOP-012 AC3/AC5).
    pub(crate) fn start_count_in(&mut self, now: u64, speed: f64) {
        let beat = self.beat(speed);
        if self.count > 0 && beat >= 1.0 {
            self.rest = (f64::from(self.count) * beat).round() as usize;
            self.clicks = (now as f64, beat, self.count);
        }
    }

    /// `rt-critical`. Of the next frames, stamped `stamps` (stream frames, `speed` per
    /// output frame) and starting at output frame `now`: how many play before a gap. 0
    /// starts the gap at `now`.
    pub(crate) fn cut(&mut self, stamps: &[f64], speed: f64, now: u64) -> usize {
        self.dist = None;
        let (rest, k) = (self.rest_len(speed), stamps.len());
        while self.queued > 0 && k > 0 {
            let s = self.seams[self.head];
            let (at, p0) = (s.at as f64, stamps[0]);
            if p0 < at {
                if rest == 0 {
                    return k;
                }
                self.dist = Some((at - p0) / speed);
                return stamps.iter().position(|&p| p >= at).unwrap_or(k);
            }
            (self.head, self.queued) = ((self.head + 1) % SEAMS, self.queued - 1);
            if rest > 0 && p0 < s.resume as f64 {
                (self.rest, self.fade_in) = (rest, self.fade);
                let beat = self.beat(speed);
                if self.every && self.count > 0 && beat >= 1.0 {
                    let a = (now + rest as u64) as f64 + (s.resume as f64 - p0) / speed;
                    self.clicks = (a - f64::from(self.count) * beat, beat, self.count);
                }
                return 0;
            }
        }
        k
    }

    /// `rt-critical`. Apply the fades (or the gap's silence) to `k` frames of planar `work`
    /// starting at output frame `now`, and add the clicks.
    pub(crate) fn shape(&mut self, work: &mut [f32], block: usize, k: usize, now: u64) {
        let resting = self.rest > 0;
        for i in 0..k {
            let mut g = 1.0;
            if resting {
                g = 0.0;
            } else if self.fade_in > 0 {
                g = rc(1.0 - self.fade_in as f64 / self.fade as f64);
                self.fade_in -= 1;
            }
            if let Some(d) = self.dist.filter(|_| !resting) {
                g *= rc((d - i as f64) / self.fade as f64);
            }
            let click = self.click(now + i as u64);
            for plane in work.chunks_mut(block) {
                plane[i] = plane[i] * g + click;
            }
        }
        if resting {
            self.rest -= k.min(self.rest);
        }
    }

    /// The count-in sample at output frame `f`.
    fn click(&self, f: u64) -> f32 {
        let (first, beat, n) = self.clicks;
        let j = ((f as f64 - first + 0.5) / beat).floor();
        if n == 0 || j < 0.0 {
            return 0.0;
        }
        let j = j.min(f64::from(n - 1));
        let t = (f as f64 - (first + j * beat).round()) / self.rate;
        if !(0.0..CLICK_MS / 1000.0).contains(&t) {
            return 0.0;
        }
        let hz = if j == 0.0 { CLICK_HZ.0 } else { CLICK_HZ.1 };
        (CLICK_AMP * (-t * 1000.0 / CLICK_DECAY_MS).exp() * (TAU * hz * t).sin()) as f32
    }
}
