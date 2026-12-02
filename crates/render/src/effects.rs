// SPDX-License-Identifier: GPL-3.0-or-later
//! Effects of an export (SPEC-EXP-003 AC1, EXP-004, EXP-022): EQ, channel mode, balance and
//! mono processing drive the same `Chain` setters as the engine; gain, fades and peak
//! normalisation are applied to the rendered samples.

use lento_dsp::stretch::{RubberBand, Stretcher, build_live};
use lento_dsp::{Chain, Source};
use lento_types::Quality;

use crate::RenderError;

pub use lento_dsp::ChannelMode;
pub use lento_dsp::eq::{BAND_RANGE_DB, BANDS as EQ_BANDS, PREAMP_RANGE_DB};

/// Longest fade (SPEC-EXP-022 AC1).
pub const MAX_FADE_SECS: f64 = 30.0;
/// Default normalisation level (SPEC-EXP-022 AC2).
pub const DEFAULT_NORMALIZE_DBFS: f32 = -1.0;

/// What an export applies besides speed and pitch. The default is neutral: nothing changes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Effects {
    /// EQ band gains in dB (31.5 Hz to 16 kHz), same ranges as live.
    pub eq_bands: [f32; EQ_BANDS],
    pub eq_preamp_db: f32,
    pub eq_bypass: bool,
    pub channel_mode: ChannelMode,
    /// -100 (left) to +100 (right).
    pub balance: f32,
    /// Mono processing: (L+R)/2 to both ears.
    pub mono: bool,
    /// Explicit gain (CLI `--gain`, or the playback volume with "apply volume to export").
    /// `None`: volume is not applied (SPEC-EXP-004).
    pub gain_db: Option<f32>,
    /// Fade lengths in seconds of output, 0 to 30.
    pub fade_in_secs: f64,
    pub fade_out_secs: f64,
    /// Peak-normalise to this level in dBFS after the limiter and fades (EXP-022 AC2).
    pub normalize_dbfs: Option<f32>,
    /// Bring the output to this integrated loudness in LUFS (SPEC-DSP-040; about -16). Skipped
    /// when `normalize_dbfs` is set (the gain is never applied twice) and for silence; the gain
    /// is capped so the peak stays at or under 0 dBFS.
    pub loudness_lufs: Option<f32>,
    /// Formant preservation in the stretcher (`SPEC-PLAY-030` AC6; off by default).
    pub formant: bool,
}

impl Default for Effects {
    fn default() -> Self {
        Self {
            eq_bands: [0.0; EQ_BANDS],
            eq_preamp_db: 0.0,
            eq_bypass: false,
            channel_mode: ChannelMode::Stereo,
            balance: 0.0,
            mono: false,
            gain_db: None,
            fade_in_secs: 0.0,
            fade_out_secs: 0.0,
            normalize_dbfs: None,
            loudness_lufs: None,
            formant: false,
        }
    }
}

impl Effects {
    /// Put the chain-side effects on `chain`, as the engine does before playing. In real-time
    /// mode a one-signal setting (`left`, `right`, `mono`, balance at an edge, mono
    /// processing) gets a one-channel stretcher swapped in before the first `process`, like
    /// live playback (SPEC-PLAY-052 AC3). `offline` stretchers cannot be swapped: they keep
    /// all channels, which gives the same ears.
    pub(crate) fn apply<Src: Source>(
        &self,
        chain: &mut Chain<Src, RubberBand>,
        rate: u32,
        quality: Quality,
        offline: bool,
    ) -> Result<(), RenderError> {
        chain.set_eq_bands(&self.eq_bands);
        chain.set_eq_preamp(self.eq_preamp_db);
        chain.set_eq_bypass(self.eq_bypass);
        chain.set_channel_mode(self.channel_mode);
        chain.set_balance(self.balance);
        chain.set_mono_processing(self.mono);
        if let Some(db) = self.gain_db {
            chain.set_volume_db(db);
        }
        if !offline && let Some(n) = chain.stretch_channels_pending() {
            let st = build_live(rate, n, quality)
                .map_err(|_| RenderError::Engine("cannot create stretcher"))?;
            if chain.swap_stretcher(st).is_err() {
                return Err(RenderError::Engine("cannot swap the stretcher"));
            }
        }
        if self.formant {
            chain.stretcher_mut().set_formant_preserved(true);
        }
        Ok(())
    }

    /// Fades, then loudness or peak normalisation, on the finished interleaved output (after
    /// the limiter). Loudness is measured after the fades, so a faded song still meets the target.
    pub(crate) fn finish(&self, samples: &mut [f32], channels: usize, rate: u32) {
        let frames = samples.len() / channels.max(1);
        let len = |secs: f64| {
            ((secs.clamp(0.0, MAX_FADE_SECS) * f64::from(rate)).round() as usize).min(frames)
        };
        let (fi, fo) = (len(self.fade_in_secs), len(self.fade_out_secs));
        // Raised cosine, like the range fades.
        let gain = |i: usize, n: usize| {
            0.5 - 0.5 * (std::f64::consts::PI * (i as f64 + 0.5) / n as f64).cos()
        };
        for i in 0..fi {
            let g = gain(i, fi) as f32;
            samples[i * channels..(i + 1) * channels]
                .iter_mut()
                .for_each(|v| *v *= g);
        }
        for i in 0..fo {
            let g = gain(i, fo) as f32;
            let f = frames - 1 - i;
            samples[f * channels..(f + 1) * channels]
                .iter_mut()
                .for_each(|v| *v *= g);
        }
        // The loudness gain never lifts a peak above -1 dBFS (lossy encoders overshoot at 0),
        // so a very dynamic song can end below the target.
        if let (Some(target), None) = (self.loudness_lufs, self.normalize_dbfs)
            && let Some(db) =
                lento_dsp::loudness::gain_to_target_db(samples, channels, rate, f64::from(target))
        {
            let peak = samples.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            let ceiling = 10f32.powf(DEFAULT_NORMALIZE_DBFS / 20.0);
            let mut g = 10f32.powf(db as f32 / 20.0);
            if peak * g > ceiling {
                g = ceiling / peak;
            }
            samples.iter_mut().for_each(|v| *v *= g);
        }
        if let Some(target) = self.normalize_dbfs {
            let peak = samples.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            if peak > 1e-9 {
                let g = 10f32.powf(target.min(0.0) / 20.0) / peak;
                samples.iter_mut().for_each(|v| *v *= g);
            }
        }
    }
}
