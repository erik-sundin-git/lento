// SPDX-License-Identifier: GPL-3.0-or-later
//! One stem's mixer setting (SPEC-DSP-041 AC4), shared by the engine and the export.

/// Gain, mute and solo of one stem. Any solo plays only the soloed stems (solo overrides
/// mute); otherwise the unmuted ones play. `Default` is neutral: 0 dB, not muted or soloed.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct StemLevel {
    /// dB; at most +6 (clamped where applied), `f32::NEG_INFINITY` is silence.
    pub gain_db: f32,
    pub mute: bool,
    pub solo: bool,
}
