// SPDX-License-Identifier: GPL-3.0-or-later
//! The gap and count-in stage, after the stretcher and before volume and the limiter
//! (SPEC-LOOP-011, SPEC-LOOP-012, SPEC-LOOP-032). The loop reader reports each wrap as a
//! [`Seam`] in stream frames (frames it handed out); the chain stamps every output frame
//! with the stream frame it plays, so the stage finds the seam in *output* time behind the
//! stretcher's latency. Fades follow each frame's stamp: the output fades out over the
//! wrap crossfade's length up to the frame that plays the seam, the lanes hold for the
//! gap, then the next pass fades in over the crossfade itself, so its first frame (A, or
//! A − pre-roll) plays at full level exactly one gap later than without a gap. Count-in
//! clicks are generated here, so EQ and pitch never touch them; they are placed against
//! the output frame that plays A, at wraps and at a loop start alike, corrected by the
//! engine's onset bias (R3 plays transients early at low speed).

use std::f64::consts::{PI, TAU};

use crate::chain::Seam;

/// Longest gap in seconds (SPEC-LOOP-011 AC1) and in beats (16 bars of 16, SPEC-LOOP-032).
pub const MAX_GAP_SECS: f64 = 10.0;
pub const MAX_GAP_BEATS: f64 = 256.0;
/// Most count-in beats (SPEC-LOOP-012 AC1).
pub const MAX_COUNT_IN: u8 = 8;
/// Longest beat length, seconds; longest gap with a lengthening count-in, seconds.
pub const MAX_BEAT_SECS: f64 = 10.0;
const MAX_REST_SECS: f64 = 3600.0;
/// Click: (accented, other) tone in Hz, amplitude, decay and length in ms.
const CLICK_HZ: (f64, f64) = (1760.0, 880.0);
const CLICK_AMP: f64 = 0.5;
const CLICK_DECAY_MS: f64 = 4.0;
const CLICK_MS: f64 = 25.0;
/// Depth of the seam queues (reader and gap stage).
pub(crate) const SEAMS: usize = 64;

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
    len: GapLen,
    beat_secs: f64,
    count: u8,
    every: bool,
    /// A count-in waits for the next loop start.
    armed: bool,
    seams: [Seam; SEAMS],
    head: usize,
    queued: usize,
    /// Silent output frames still to emit.
    rest: usize,
    /// The wrap whose gap ends ahead (fade-out), the one fading in after its gap.
    ahead: Option<Seam>,
    fading: Option<Seam>,
    /// Count-in: first click (output frame), beat (output frames), number of clicks.
    clicks: (f64, f64, u8),
}

/// Raised cosine from 0 (t = 0) to 1 (t = 1).
fn rc(t: f64) -> f32 {
    (0.5 - 0.5 * (PI * t.clamp(0.0, 1.0)).cos()) as f32
}

impl Gap {
    pub(crate) fn new(rate: u32) -> Self {
        Self {
            rate: f64::from(rate),
            len: GapLen::Seconds(0.0),
            beat_secs: 0.0,
            count: 0,
            every: false,
            armed: false,
            seams: [Seam::default(); SEAMS],
            head: 0,
            queued: 0,
            rest: 0,
            ahead: None,
            fading: None,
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
            self.beat_secs = secs.clamp(0.0, MAX_BEAT_SECS);
        }
    }

    pub(crate) fn set_count_in(&mut self, beats: u8, every_pass: bool) {
        (self.count, self.every) = (beats.min(MAX_COUNT_IN), every_pass);
    }

    /// Play the count-in at the next loop start the source reports.
    pub(crate) fn arm_count_in(&mut self) {
        self.armed = true;
    }

    /// `rt-critical`. Queue a wrap or loop start (oldest dropped when full).
    pub(crate) fn push(&mut self, s: Seam) {
        if self.queued == SEAMS {
            (self.head, self.queued) = ((self.head + 1) % SEAMS, SEAMS - 1);
        }
        self.seams[(self.head + self.queued) % SEAMS] = s;
        self.queued += 1;
    }

    /// Whether a seam can start a gap (the chain then reads the source a little ahead).
    pub(crate) fn active(&self) -> bool {
        !matches!(self.len, GapLen::Seconds(0.0) | GapLen::Beats(0.0)) || self.count > 0
    }

    pub(crate) fn resting(&self) -> usize {
        self.rest
    }

    fn beat(&self, speed: f64) -> f64 {
        self.beat_secs * self.rate / speed
    }

    /// Clicks before seam `s` and its gap in output frames, lengthened so the clicks fit
    /// before A (SPEC-LOOP-012 AC3; a pre-roll plays under them) and an early onset `bias`.
    fn plan(&self, s: &Seam, speed: f64, bias: f64) -> (bool, usize) {
        let beat = self.beat(speed);
        let counts = self.count > 0 && beat >= 1.0 && if s.start { self.armed } else { self.every };
        let mut g = match (s.start, self.len) {
            (true, _) => 0.0,
            (_, GapLen::Seconds(x)) => x * self.rate,
            (_, GapLen::Beats(n)) => n * beat,
        };
        if counts {
            let pre = (s.a - s.resume) as f64 / speed;
            // An early onset needs that much more room; a late one only moves the clicks
            // later, which needs no extra gap.
            g = g.max(f64::from(self.count) * beat - pre - bias.min(0.0));
        }
        (
            counts,
            g.round().clamp(0.0, MAX_REST_SECS * self.rate) as usize,
        )
    }

    /// `rt-critical`. Of the next frames, stamped `stamps` (stream frames, `speed` per
    /// output frame) and starting at output frame `now`: how many play before a gap. 0
    /// starts the gap at `now`. `bias`: output frames the lane plays a transient after its
    /// stamp ([`Stretcher::onset_bias`](crate::stretch::Stretcher::onset_bias)).
    pub(crate) fn cut(&mut self, stamps: &[f64], speed: f64, now: u64, bias: f64) -> usize {
        self.ahead = None;
        let k = stamps.len();
        while self.queued > 0 && k > 0 {
            let s = self.seams[self.head];
            let (counts, rest) = self.plan(&s, speed, bias);
            let (at, p0) = (s.at as f64, stamps[0]);
            if p0 < at {
                // Stop at the seam even without a gap, so the next cut pops it on time
                // (else it is a slice late and skipped as stale, dropping its count-in).
                if rest > 0 {
                    self.ahead = Some(s);
                }
                return stamps.iter().position(|&p| p >= at).unwrap_or(k);
            }
            (self.head, self.queued) = ((self.head + 1) % SEAMS, self.queued - 1);
            self.armed &= !s.start;
            if p0 - at >= (s.resume - s.at).max(1) as f64 + speed {
                continue; // passed long ago (settings changed)
            }
            if counts {
                let a = (now + rest as u64) as f64 + (s.a as f64 - p0) / speed + bias;
                let beat = self.beat(speed);
                self.clicks = (a - f64::from(self.count) * beat, beat, self.count);
            }
            if rest > 0 {
                self.rest = rest;
                self.fading = Some(s).filter(|s| s.resume > s.at);
                return 0;
            }
        }
        k
    }

    /// `rt-critical`. Apply the fades (or the gap's silence) to `k` frames of planar `work`
    /// starting at output frame `now`, stamped `stamps` (`None` in a gap), and add the
    /// clicks.
    pub(crate) fn shape(
        &mut self,
        work: &mut [f32],
        block: usize,
        k: usize,
        now: u64,
        stamps: Option<&[f64]>,
    ) {
        let resting = self.rest > 0;
        for i in 0..k {
            let mut g = if resting { 0.0 } else { 1.0 };
            if let Some(p) = stamps.filter(|_| !resting).map(|s| s[i]) {
                if let Some(f) = self.fading {
                    if p < f.resume as f64 {
                        g *= rc((p - f.at as f64) / (f.resume - f.at) as f64);
                    } else {
                        self.fading = None;
                    }
                }
                if let Some(s) = self.ahead.filter(|s| s.resume > s.at) {
                    g *= rc((s.at as f64 - p) / (s.resume - s.at) as f64);
                }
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
