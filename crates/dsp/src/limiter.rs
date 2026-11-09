// SPDX-License-Identifier: GPL-3.0-or-later
//! Look-ahead peak limiter, the last stage of the chain (SPEC-DSP-030/031).
//!
//! Per frame, the gain needed to keep the loudest channel at the ceiling (channels are
//! linked, so the stereo image holds) goes through a sliding minimum over the look-ahead
//! window, an exponential release, and a moving average of the same window length. The
//! audio is delayed by the window length minus one, so the averaged gain at every output
//! sample is at most the gain that sample needs: peaks are caught without a hard edge. A
//! final clamp guards against rounding. A signal that never exceeds the ceiling passes
//! bit for bit (only delayed). Switched off, the gain stays 1 and samples are clamped to
//! ±1.0 instead (SPEC-DSP-031).

/// Ceiling in dBFS, sample peak (SPEC-DSP-030 AC1).
pub const CEILING_DBFS: f32 = -1.0;
/// Look-ahead (and latency) in ms (SPEC-DSP-030 AC3: ≤ 5 ms).
pub const LOOKAHEAD_MS: f64 = 4.0;
/// Release time constant in ms (SPEC-DSP-030 AC3: 50–200 ms).
pub const RELEASE_MS: f64 = 100.0;
/// Output samples are clamped to ± this value when the limiter is off (SPEC-DSP-031).
pub const HARD_CLAMP: f32 = 1.0;
/// Gain reduction above which the GUI lights its clip indicator (SPEC-DSP-030 AC4).
pub const CLIP_INDICATOR_DB: f32 = 6.0;

/// A release this close to unity snaps to exactly 1, so the limiter becomes transparent
/// again after a peak (−0.00001 dB step).
const SNAP: f64 = 1e-6;

/// The limiter. Build it off the real-time thread; [`Limiter::process`] is `rt-critical`.
#[derive(Debug)]
pub struct Limiter {
    channels: usize,
    ceiling: f32,
    enabled: bool,
    /// Window length `L` (frames); the delay is `L - 1`.
    window: usize,
    /// Interleaved delay line, `(L - 1) * channels`.
    delay: Vec<f32>,
    delay_pos: usize,
    /// Monotonic deque for the sliding minimum: frame index and required gain.
    min_idx: Vec<u64>,
    min_val: Vec<f32>,
    min_head: usize,
    min_len: usize,
    frame: u64,
    /// Envelope and release step in f64: in f32 the release step rounds to zero near
    /// unity and the gain would stick just below 1.
    env: f64,
    release: f64,
    /// Moving average of the envelope.
    avg: Vec<f32>,
    avg_pos: usize,
    avg_sum: f64,
    /// Lowest gain since [`Limiter::take_gain_reduction_db`].
    min_gain: f32,
}

impl Limiter {
    /// A limiter for `channels` interleaved channels at `sample_rate`, switched on.
    /// Allocates.
    pub fn new(sample_rate: u32, channels: usize) -> Self {
        let sr = f64::from(sample_rate);
        let delay = ((LOOKAHEAD_MS * sr / 1000.0).round() as usize).max(1);
        let window = delay + 1;
        Self {
            channels,
            ceiling: 10f32.powf(CEILING_DBFS / 20.0),
            enabled: true,
            window,
            delay: vec![0.0; delay * channels],
            delay_pos: 0,
            min_idx: vec![0; window],
            min_val: vec![1.0; window],
            min_head: 0,
            min_len: 0,
            frame: 0,
            env: 1.0,
            release: 1.0 - (-1000.0 / (RELEASE_MS * sr)).exp(),
            avg: vec![1.0; window],
            avg_pos: 0,
            avg_sum: window as f64,
            min_gain: 1.0,
        }
    }

    /// Latency in frames (SPEC-DSP-030 AC3: position reporting adds it).
    pub fn latency(&self) -> usize {
        self.window - 1
    }

    /// Switch limiting on, or off for the hard clamp (SPEC-DSP-030 AC5). Turning it off
    /// mid-stream releases any gain reduction smoothly. `rt-critical`.
    pub fn set_enabled(&mut self, on: bool) {
        self.enabled = on;
    }

    /// Whether limiting is on.
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// The highest gain reduction in dB (≥ 0) since the last call, then resets it
    /// (SPEC-DSP-030 AC4). `rt-critical`.
    pub fn take_gain_reduction_db(&mut self) -> f32 {
        let db = -20.0 * self.min_gain.log10();
        self.min_gain = 1.0;
        db.max(0.0)
    }

    /// `rt-critical`. Limit one interleaved frame in place: `frame` goes in and comes out
    /// [`Limiter::latency`] frames later. Non-finite samples (NaN, ±inf) are replaced by 0.
    pub fn process(&mut self, frame: &mut [f32]) {
        let ch = self.channels;
        // NaN would skip the peak and ±inf would poison the gain: treat them as silence.
        for x in &mut frame[..ch] {
            if !x.is_finite() {
                *x = 0.0;
            }
        }
        let peak = frame[..ch].iter().fold(0.0f32, |m, x| m.max(x.abs()));
        let need = if self.enabled && peak > self.ceiling {
            self.ceiling / peak
        } else {
            1.0
        };
        let hold = f64::from(self.sliding_min(need));
        self.env = if hold < self.env {
            hold
        } else {
            let e = self.env + (hold - self.env) * self.release;
            if e >= 1.0 - SNAP { 1.0 } else { e }
        };
        self.avg_sum += self.env - f64::from(self.avg[self.avg_pos]);
        self.avg[self.avg_pos] = self.env as f32;
        self.avg_pos += 1;
        if self.avg_pos == self.window {
            // Re-sum once per window so rounding never accumulates.
            self.avg_pos = 0;
            self.avg_sum = self.avg.iter().map(|&g| f64::from(g)).sum();
        }
        let gain = ((self.avg_sum / self.window as f64) as f32).min(1.0);
        self.min_gain = self.min_gain.min(gain);
        let limit = if self.enabled {
            self.ceiling
        } else {
            HARD_CLAMP
        };
        let slot = &mut self.delay[self.delay_pos * ch..(self.delay_pos + 1) * ch];
        for (x, d) in frame[..ch].iter_mut().zip(slot) {
            let delayed = std::mem::replace(d, *x);
            *x = (delayed * gain).clamp(-limit, limit);
        }
        self.delay_pos = (self.delay_pos + 1) % (self.window - 1);
        self.frame += 1;
    }

    /// Push `need` for the current frame and return the minimum over the last `window`
    /// frames (a monotonic deque in fixed rings: O(1) amortised, no allocation).
    fn sliding_min(&mut self, need: f32) -> f32 {
        let w = self.window;
        // Expire first, so at most `w - 1` older entries remain and the push fits.
        if self.min_len > 0 && self.min_idx[self.min_head] + w as u64 <= self.frame {
            self.min_head = (self.min_head + 1) % w;
            self.min_len -= 1;
        }
        while self.min_len > 0 {
            let back = (self.min_head + self.min_len - 1) % w;
            if self.min_val[back] < need {
                break;
            }
            self.min_len -= 1;
        }
        let at = (self.min_head + self.min_len) % w;
        (self.min_idx[at], self.min_val[at]) = (self.frame, need);
        self.min_len += 1;
        self.min_val[self.min_head]
    }
}
