// SPDX-License-Identifier: GPL-3.0-or-later
//! Channel matrix: channel modes (SPEC-PLAY-052), balance (SPEC-PLAY-051) and mono
//! processing (SPEC-PLAY-042) as one 2×2 matrix `[Lout;Rout] = M·[L;R]`, ramped over
//! [`MATRIX_RAMP_MS`] on every change (SPEC-DSP-002). It sits before the stretcher.
//!
//! The matrix is `B·Mode`: the mode first, then balance blends the two resulting ears
//! with the formula of SPEC-PLAY-051 AC1. Mono processing then replaces both rows with
//! their average, the mono mix of what would be heard. When both rows are equal, one
//! channel is enough for the stretcher ([`Matrix::mono_source`]). Only stereo is
//! matrixed; other channel counts pass through unchanged.

use crate::ramp::Ramp;

/// Length of the crossfade between two matrices (SPEC-PLAY-052 AC2).
pub const MATRIX_RAMP_MS: f64 = 10.0;
/// Balance range: −100 (left only) ..= +100 (right only).
pub const MAX_BALANCE: f32 = 100.0;

/// Channel mode (SPEC-PLAY-052).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ChannelMode {
    /// Identity.
    #[default]
    Stereo,
    /// L to both ears.
    Left,
    /// R to both ears.
    Right,
    /// (L+R)/2 to both ears (−6 dB sum).
    Mono,
    /// L and R exchanged.
    Swap,
    /// R polarity inverted.
    Invert,
}

impl ChannelMode {
    fn matrix(self) -> [[f32; 2]; 2] {
        match self {
            Self::Stereo => [[1.0, 0.0], [0.0, 1.0]],
            Self::Left => [[1.0, 0.0], [1.0, 0.0]],
            Self::Right => [[0.0, 1.0], [0.0, 1.0]],
            Self::Mono => [[0.5, 0.5], [0.5, 0.5]],
            Self::Swap => [[0.0, 1.0], [1.0, 0.0]],
            Self::Invert => [[1.0, 0.0], [0.0, -1.0]],
        }
    }
}

/// The settled matrix for `mode`, `balance` (clamped to ±100; NaN counts as 0) and the
/// mono-processing flag. Rows that differ by less than 1e-6 are made identical. Pure,
/// `rt-critical`.
pub fn target_matrix(mode: ChannelMode, balance: f32, mono: bool) -> [[f32; 2]; 2] {
    let b = if balance.is_nan() {
        0.0
    } else {
        balance.clamp(-MAX_BALANCE, MAX_BALANCE)
    };
    let a = b.abs() / MAX_BALANCE;
    let side = usize::from(b > 0.0);
    // B = (1 − a)·I + a·M_side, where M_side copies channel `side` to both ears.
    let mut bal = [[1.0 - a, 0.0], [0.0, 1.0 - a]];
    bal[0][side] += a;
    bal[1][side] += a;
    let md = mode.matrix();
    let mut m = [[0.0f32; 2]; 2];
    for (row, brow) in m.iter_mut().zip(&bal) {
        for (j, v) in row.iter_mut().enumerate() {
            *v = brow[0] * md[0][j] + brow[1] * md[1][j];
        }
    }
    if mono {
        let avg = [0.5 * (m[0][0] + m[1][0]), 0.5 * (m[0][1] + m[1][1])];
        m = [avg, avg];
    }
    if (m[0][0] - m[1][0]).abs() < 1e-6 && (m[0][1] - m[1][1]).abs() < 1e-6 {
        m[1] = m[0];
    }
    m
}

const IDENTITY: [f32; 4] = [1.0, 0.0, 0.0, 1.0];

fn flat(m: [[f32; 2]; 2]) -> [f32; 4] {
    [m[0][0], m[0][1], m[1][0], m[1][1]]
}

/// The channel matrix stage. Allocation-free; all methods after [`Matrix::new`] are
/// `rt-critical`.
#[derive(Debug)]
pub struct Matrix {
    channels: usize,
    ramp_len: u32,
    mode: ChannelMode,
    balance: f32,
    mono: bool,
    /// Coefficients (m00, m01, m10, m11) the current ramp starts from and heads for.
    from: [f32; 4],
    to: [f32; 4],
    /// Blend 0 → 1 from `from` to `to` (raised cosine).
    blend: Ramp,
    /// Frames left in the ramp; 0 = settled on `to`.
    remaining: u32,
}

impl Matrix {
    /// A matrix for `channels` interleaved channels at `sample_rate`, settled on stereo,
    /// balance 0, mono processing off (identity).
    pub fn new(sample_rate: u32, channels: usize) -> Self {
        let ramp_len = (MATRIX_RAMP_MS * f64::from(sample_rate) / 1000.0).round() as u32;
        Self {
            channels,
            ramp_len: ramp_len.max(1),
            mode: ChannelMode::Stereo,
            balance: 0.0,
            mono: false,
            from: IDENTITY,
            to: IDENTITY,
            blend: Ramp::new(1.0),
            remaining: 0,
        }
    }

    /// Set the channel mode; ramps. `rt-critical`.
    pub fn set_mode(&mut self, mode: ChannelMode) {
        self.mode = mode;
        self.retarget();
    }

    /// Set balance, clamped to ±100; NaN is ignored. Ramps. `rt-critical`.
    pub fn set_balance(&mut self, balance: f32) {
        if balance.is_nan() {
            return;
        }
        self.balance = balance.clamp(-MAX_BALANCE, MAX_BALANCE);
        self.retarget();
    }

    /// Switch mono processing (SPEC-PLAY-042) on or off; ramps. `rt-critical`.
    pub fn set_mono_processing(&mut self, on: bool) {
        self.mono = on;
        self.retarget();
    }

    /// The channel mode.
    pub fn mode(&self) -> ChannelMode {
        self.mode
    }

    /// The balance, −100 ..= +100.
    pub fn balance(&self) -> f32 {
        self.balance
    }

    /// Whether mono processing is on.
    pub fn mono_processing(&self) -> bool {
        self.mono
    }

    /// The matrix the stage settles on.
    pub fn target(&self) -> [[f32; 2]; 2] {
        [[self.to[0], self.to[1]], [self.to[2], self.to[3]]]
    }

    /// True when the settled output is the same signal in both ears, so the stretcher
    /// needs only one channel (SPEC-PLAY-052 AC3, SPEC-PLAY-042): the chain may stretch
    /// output channel 0 and copy it. Always true for mono input, false above two
    /// channels. Describes the target, not a ramp under way. `rt-critical`.
    pub fn mono_source(&self) -> bool {
        match self.channels {
            1 => true,
            2 => self.to[0..2] == self.to[2..4],
            _ => false,
        }
    }

    fn retarget(&mut self) {
        let to = flat(target_matrix(self.mode, self.balance, self.mono));
        if to == self.to {
            return;
        }
        self.from = self.current();
        self.to = to;
        self.blend = Ramp::new(0.0);
        self.blend.set(1.0, self.ramp_len);
        self.remaining = self.ramp_len;
    }

    /// The coefficients for the next frame.
    fn current(&self) -> [f32; 4] {
        if self.remaining == 0 {
            return self.to;
        }
        let t = self.blend.value();
        std::array::from_fn(|i| self.from[i] + (self.to[i] - self.from[i]) * t)
    }

    /// `rt-critical`. Apply the matrix in place to interleaved whole frames. Identity
    /// (settled) and non-stereo input leave the samples untouched (bit-exact).
    pub fn process(&mut self, interleaved: &mut [f32]) {
        if self.channels != 2 || (self.remaining == 0 && self.to == IDENTITY) {
            return;
        }
        let mut frames = interleaved.as_chunks_mut::<2>().0.iter_mut();
        while self.remaining > 0 {
            let Some(f) = frames.next() else { return };
            let c = self.current();
            self.blend.next();
            self.remaining -= 1;
            apply(c, f);
        }
        let c = self.to;
        for f in frames {
            apply(c, f);
        }
    }
}

/// `rt-critical`.
#[inline]
fn apply(c: [f32; 4], f: &mut [f32; 2]) {
    let (l, r) = (f[0], f[1]);
    f[0] = c[0] * l + c[1] * r;
    f[1] = c[2] * l + c[3] * r;
}
