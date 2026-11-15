// SPDX-License-Identifier: GPL-3.0-or-later
//! The drawn playhead (`SPEC-PLAY-012`, `SPEC-GUI-002` AC6): interpolates between engine
//! snapshots so the line moves smoothly at the display rate, whatever the snapshot rate.
//!
//! The engine already reports the position the listener hears (latency compensated). This
//! type only extrapolates it at the speed, adds the manual output offset and keeps the
//! result monotonic. No I/O, no clock of its own: every call passes an `Instant`.

use slowdown_engine::PlayState;
use std::time::{Duration, Instant};

/// Largest manual offset in either direction, in ms (`SPEC-PLAY-012` AC2).
pub const MAX_OFFSET_MS: i32 = 500;
/// A snapshot further than this from the estimate is a jump (seek): the estimate snaps.
const SNAP_SECS: f64 = 0.050;
/// A playing position that has not changed for this long is a rest (gap, count-in hold).
const REST_AFTER: Duration = Duration::from_millis(40);
/// How much of a small disagreement one new snapshot corrects. Snapshots are up to one
/// refresh (10 ms) old, so a low gain averages that age out instead of showing it.
const GAIN: f64 = 0.2;

/// Estimates the playhead between snapshots.
#[derive(Debug, Clone)]
pub struct PlayheadEstimator {
    anchor: f64,
    at: Instant,
    speed: f64,
    playing: bool,
    resting: bool,
    /// The loop `(A, B)` in seconds while looping is on: the estimate never passes B.
    region: Option<(f64, f64)>,
    seen: f64,
    seen_at: Instant,
    snap: bool,
    floor: f64,
    offset_ms: i32,
}

impl PlayheadEstimator {
    /// A stopped estimator at 0 s.
    pub fn new(now: Instant) -> Self {
        Self {
            anchor: 0.0,
            at: now,
            speed: 1.0,
            playing: false,
            resting: false,
            region: None,
            seen: f64::NAN,
            seen_at: now,
            snap: true,
            floor: f64::NEG_INFINITY,
            offset_ms: 0,
        }
    }

    /// Sets the manual output offset (`playhead_offset_ms`), clamped to -500..=500. Positive
    /// means the sound arrives later than the engine thinks, so the line is drawn earlier.
    pub fn set_offset_ms(&mut self, ms: i32) {
        let ms = ms.clamp(-MAX_OFFSET_MS, MAX_OFFSET_MS);
        if ms != self.offset_ms {
            self.offset_ms = ms;
            self.floor = f64::NEG_INFINITY;
        }
    }

    /// The offset in use, after clamping.
    pub fn offset_ms(&self) -> i32 {
        self.offset_ms
    }

    /// Feeds one engine snapshot: its position in seconds, the state, the speed ratio and the
    /// loop `(A, B)` in seconds when looping is on. Call it on every new snapshot (calling it
    /// every frame is fine).
    pub fn feed(
        &mut self,
        pos: f64,
        state: PlayState,
        speed: f64,
        region: Option<(f64, f64)>,
        now: Instant,
    ) {
        if !pos.is_finite() || !speed.is_finite() {
            return; // a bad snapshot must not poison the anchor
        }
        let was = self.playing;
        self.playing = state == PlayState::Playing;
        if region != self.region {
            self.floor = f64::NEG_INFINITY;
        }
        self.region = region;
        if !self.playing || !was || self.snap {
            self.jump(pos, speed, now);
            return;
        }
        let predicted = self.raw(now);
        self.speed = speed;
        if pos.to_bits() != self.seen.to_bits() {
            self.seen = pos;
            self.seen_at = now;
            self.resting = false;
            let err = pos - predicted;
            if err.abs() > SNAP_SECS {
                self.jump(pos, speed, now);
            } else {
                self.anchor = predicted + GAIN * err;
                self.at = now;
            }
        } else if !self.resting && now.saturating_duration_since(self.seen_at) > REST_AFTER {
            self.resting = true;
            self.anchor = pos;
            self.at = now;
        }
    }

    /// A `LoopWrapped` event: the estimate moves to A now and takes the exact position from
    /// the next snapshot (which also covers a pre-roll before A).
    pub fn wrapped(&mut self, now: Instant) {
        if let Some((a, _)) = self.region {
            self.anchor = a;
            self.at = now;
            self.resting = false;
            self.floor = f64::NEG_INFINITY;
        }
        self.snap = true;
    }

    /// The position to draw, in seconds of the song, at `now`.
    /// The offset applies in every state, so play/pause doesn't move the line. While the
    /// position is inside the loop, the result stays inside it too (the offset never draws
    /// the line past B or before A); a pre-roll before A is still shown.
    pub fn at(&mut self, now: Instant) -> f64 {
        let raw = self.raw(now);
        if !raw.is_finite() {
            return if self.floor.is_finite() {
                self.floor
            } else {
                0.0
            };
        }
        let mut v = raw - f64::from(self.offset_ms) / 1e3;
        if let Some((a, b)) = self.region
            && (a..=b).contains(&raw)
        {
            v = v.clamp(a, b);
        }
        v = v.max(0.0);
        if self.playing {
            v = v.max(self.floor);
            self.floor = v;
        }
        v
    }

    fn jump(&mut self, pos: f64, speed: f64, now: Instant) {
        self.anchor = pos;
        self.at = now;
        self.speed = speed;
        self.seen = pos;
        self.seen_at = now;
        self.resting = false;
        self.snap = false;
        self.floor = f64::NEG_INFINITY;
    }

    /// The extrapolated position before the offset: held while paused or resting, never
    /// past B while looping (unless the position started beyond B).
    fn raw(&self, now: Instant) -> f64 {
        if !self.playing || self.resting {
            return self.anchor;
        }
        let t = self.anchor + now.saturating_duration_since(self.at).as_secs_f64() * self.speed;
        match self.region {
            Some((_, b)) if self.anchor <= b => t.min(b),
            _ => t,
        }
    }
}

#[cfg(test)]
mod tests;
