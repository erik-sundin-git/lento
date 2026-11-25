// SPDX-License-Identifier: GPL-3.0-or-later
//! Effect settings (M4-08): the graphic EQ (`SPEC-DSP-010..012`), the channel matrix
//! (`SPEC-PLAY-051/052`, mono processing `SPEC-PLAY-042`) and the limiter switch
//! (`SPEC-DSP-030` AC5). Front ends never depend on `dsp`: the types they need are
//! re-exported here.

use lento_dsp::eq::{BAND_RANGE_DB, PREAMP_RANGE_DB, STEP_DB};
use lento_dsp::matrix::MAX_BALANCE;
use lento_types::RangeWarning;

pub use lento_dsp::ChannelMode;
pub use lento_dsp::eq::{
    BAND_HZ as EQ_BAND_HZ, BANDS as EQ_BANDS, PRESETS as EQ_PRESETS, Preset as EqPreset,
    preset as eq_preset,
};

/// The highest volume, in dB (`SPEC-PLAY-050` AC1: up to +12 dB, the limiter keeps the
/// output below −1 dBFS).
pub const MAX_VOLUME_DB: f32 = lento_dsp::chain::MAX_VOLUME_DB;

/// Gain reduction above which the clip light is on (`SPEC-DSP-030` AC4).
pub const CLIP_INDICATOR_DB: f32 = lento_dsp::limiter::CLIP_INDICATOR_DB;

/// The graphic EQ settings. Flat and not bypassed by default.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct EqSettings {
    /// Band gains in dB, 31.5 Hz to 16 kHz ([`EQ_BAND_HZ`]), −12..=+12 in 0.5 dB steps.
    pub bands: [f32; EQ_BANDS],
    /// Preamp in dB, −12..=+6 in 0.5 dB steps, before the bands.
    pub preamp_db: f32,
    /// EQ bypass: plays flat, keeping the values (`SPEC-DSP-011`).
    pub bypass: bool,
}

impl EqSettings {
    /// A preset's bands and preamp, not bypassed.
    pub fn from_preset(p: &EqPreset) -> Self {
        Self {
            bands: p.bands,
            preamp_db: p.preamp_db,
            bypass: false,
        }
    }
}

/// The channel modes in a fixed order, for the atomics that carry them.
pub(crate) const MODES: [ChannelMode; 6] = [
    ChannelMode::Stereo,
    ChannelMode::Left,
    ChannelMode::Right,
    ChannelMode::Mono,
    ChannelMode::Swap,
    ChannelMode::Invert,
];

pub(crate) fn mode_index(m: ChannelMode) -> u8 {
    MODES.iter().position(|&x| x == m).unwrap_or(0) as u8
}

pub(crate) fn mode_at(i: u8) -> ChannelMode {
    MODES.get(usize::from(i)).copied().unwrap_or_default()
}

fn warning(what: &'static str, requested: f32, used: f32, unit: &str) -> RangeWarning {
    RangeWarning {
        what,
        requested: format!("{requested}{unit}"),
        used: format!("{used}{unit}"),
    }
}

/// `db` clamped to `lo..=hi` and rounded to 0.5 dB (NaN: 0 dB), warning when it was out
/// of range or NaN (not for the rounding alone).
fn step_db(what: &'static str, db: f32, (lo, hi): (f32, f32)) -> (f32, Option<RangeWarning>) {
    let v = if db.is_nan() { 0.0 } else { db.clamp(lo, hi) };
    let used = ((v / STEP_DB).round() * STEP_DB).clamp(lo, hi);
    let out = db.is_nan() || v != db;
    (used, out.then(|| warning(what, db, used, " dB")))
}

/// An EQ band gain, clamped and rounded.
pub(crate) fn band_db(db: f32) -> (f32, Option<RangeWarning>) {
    step_db("EQ band", db, BAND_RANGE_DB)
}

/// The EQ preamp, clamped and rounded.
pub(crate) fn preamp_db(db: f32) -> (f32, Option<RangeWarning>) {
    step_db("EQ preamp", db, PREAMP_RANGE_DB)
}

/// The balance, clamped to ±100 (NaN: 0).
pub(crate) fn balance(b: f32) -> (f32, Option<RangeWarning>) {
    let used = if b.is_nan() {
        0.0
    } else {
        b.clamp(-MAX_BALANCE, MAX_BALANCE)
    };
    let out = b.is_nan() || used != b;
    (used, out.then(|| warning("balance", b, used, "")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_clamped_and_rounded_and_modes_round_trip() {
        assert_eq!(band_db(3.3), (3.5, None));
        assert_eq!(band_db(13.0).0, 12.0);
        assert!(band_db(13.0).1.is_some());
        assert_eq!(band_db(f32::NAN).0, 0.0);
        assert_eq!(preamp_db(7.0).0, 6.0);
        assert_eq!(preamp_db(-12.2).0, -12.0);
        assert_eq!(balance(-150.0).0, -100.0);
        assert_eq!(balance(40.5), (40.5, None));
        for m in MODES {
            assert_eq!(mode_at(mode_index(m)), m);
        }
    }
}
