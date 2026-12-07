// SPDX-License-Identifier: GPL-3.0-or-later
//! Per-sample parameter ramps (SPEC-DSP-002): every change glides to its target over a
//! fixed number of frames along a raised-cosine curve, so neither the value nor its slope
//! jumps. Ramps count frames, never blocks, so the result does not depend on block size.

use std::f64::consts::PI;

/// A value that glides to its target. All methods are `rt-critical`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ramp {
    from: f32,
    to: f32,
    len: u32,
    pos: u32,
}

impl Ramp {
    /// A settled ramp at `value`.
    pub(crate) fn new(value: f32) -> Self {
        Self {
            from: value,
            to: value,
            len: 0,
            pos: 0,
        }
    }

    /// Glide from the current value to `target` over `len` frames (at least 1). Setting the
    /// target it already heads for changes nothing.
    pub(crate) fn set(&mut self, target: f32, len: u32) {
        if target == self.to {
            return;
        }
        self.from = self.value();
        self.to = target;
        self.len = len.max(1);
        self.pos = 0;
    }

    /// The value the next [`Ramp::next`] returns.
    /// Jump to the target: no glide. `rt-critical`.
    pub(crate) fn snap(&mut self) {
        self.from = self.to;
        self.pos = self.len;
    }

    /// True once the target is reached (no glide under way).
    pub(crate) fn settled(&self) -> bool {
        self.pos >= self.len
    }

    pub(crate) fn value(&self) -> f32 {
        if self.pos >= self.len {
            return self.to;
        }
        let t = f64::from(self.pos) / f64::from(self.len);
        let shape = 0.5 - 0.5 * (PI * t).cos();
        self.from + (self.to - self.from) * shape as f32
    }

    /// The value for this frame; advances one frame.
    pub(crate) fn next(&mut self) -> f32 {
        let v = self.value();
        if self.pos < self.len {
            self.pos += 1;
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::Ramp;

    #[test]
    fn reaches_target_after_len_frames_and_starts_from_current() {
        let mut r = Ramp::new(1.0);
        r.set(0.0, 4);
        let v: Vec<f32> = (0..5).map(|_| r.next()).collect();
        assert_eq!(v[0], 1.0);
        assert!(v[1] < 1.0 && v[1] > v[2] && v[2] > v[3]);
        assert_eq!(v[4], 0.0);
        r.set(1.0, 4);
        assert_eq!(r.next(), 0.0, "a new ramp starts where the old one is");
    }
}
