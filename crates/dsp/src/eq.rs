// SPDX-License-Identifier: GPL-3.0-or-later
//! 10-band graphic EQ (SPEC-DSP-010..012): a preamp, then ten RBJ "Audio EQ Cookbook"
//! biquads per channel (a low shelf, eight one-octave peaks, a high shelf).
//!
//! Smoothing (SPEC-DSP-002): every band gain and the preamp glide to their target along a
//! raised cosine over [`RAMP_MS`]. The gain is sampled every 16 frames, coefficients are
//! computed there from it (one `powf`, no allocation) and interpolated linearly per frame
//! in between, so neither the coefficients nor the output jump. The grid counts frames,
//! never calls, so the output does not depend on the block size.
//!
//! Bypass (SPEC-DSP-011): bypass ramps every band and the preamp to 0 dB, keeping the
//! stored values. Once everything sits at 0 dB (bypassed or all-zero) and the filters'
//! tails have died away, `process` returns without touching the audio: bit-exact.

use crate::ramp::Ramp;
use std::f64::consts::{PI, SQRT_2};

/// Number of bands.
pub const BANDS: usize = 10;
/// Band frequencies in Hz, ISO octave centres (SPEC-DSP-010 AC1). For the shelves it is
/// the frequency of half the shelf gain.
pub const BAND_HZ: [f64; BANDS] = [
    31.5, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];
/// Q of the peaking bands: one octave (SPEC-DSP-010 AC2). Shelves use slope S = 1.
pub const PEAK_Q: f64 = SQRT_2;
/// Band gain range in dB (SPEC-DSP-010 AC3).
pub const BAND_RANGE_DB: (f32, f32) = (-12.0, 12.0);
/// Preamp range in dB (SPEC-DSP-010 AC4).
pub const PREAMP_RANGE_DB: (f32, f32) = (-12.0, 6.0);
/// Gains are rounded to this step.
pub const STEP_DB: f32 = 0.5;
/// Ramp length of every parameter change (SPEC-DSP-002: ≤ 20 ms).
pub const RAMP_MS: f64 = 20.0;
/// Bands above this fraction of the sample rate are off (SPEC-DSP-010 AC7).
pub const MAX_BAND_FRACTION: f64 = 0.45;

/// Frames between gain samples; coefficients are interpolated linearly in between.
const SEG: usize = 16;
/// Filter state below this (−180 dB) counts as silence: the EQ may then go idle.
const SETTLED: f64 = 1e-9;
/// State below this is flushed to 0 (no denormals in long silences).
const TINY: f64 = 1e-30;

/// Normalised biquad: b0, b1, b2, a1, a2 (a0 = 1).
type Coefs = [f64; 5];
const IDENTITY: Coefs = [1.0, 0.0, 0.0, 0.0, 0.0];

#[derive(Clone, Copy, Debug)]
enum Shape {
    LowShelf,
    Peak,
    HighShelf,
}

#[derive(Clone, Copy, Debug)]
struct Band {
    shape: Shape,
    cos: f64,
    alpha: f64,
    enabled: bool,
    /// Effective gain in dB (0 while bypassed), sampled once per segment.
    gain: Ramp,
    /// Gain of `target`.
    applied: f32,
    c: Coefs,
    dc: Coefs,
    target: Coefs,
}

impl Band {
    /// RBJ cookbook coefficients for `db`. At exactly 0 dB the numerator equals the
    /// denominator, so the band passes the signal unchanged with any state.
    fn coefs(&self, db: f32) -> Coefs {
        if !self.enabled {
            return IDENTITY;
        }
        let (c, al) = (self.cos, self.alpha);
        let a = 10f64.powf(f64::from(db) / 40.0);
        let r = 2.0 * a.sqrt() * al;
        let (b, d) = match self.shape {
            Shape::Peak => (
                [1.0 + al * a, -2.0 * c, 1.0 - al * a],
                [1.0 + al / a, -2.0 * c, 1.0 - al / a],
            ),
            Shape::LowShelf => (
                [
                    a * ((a + 1.0) - (a - 1.0) * c + r),
                    2.0 * a * ((a - 1.0) - (a + 1.0) * c),
                    a * ((a + 1.0) - (a - 1.0) * c - r),
                ],
                [
                    (a + 1.0) + (a - 1.0) * c + r,
                    -2.0 * ((a - 1.0) + (a + 1.0) * c),
                    (a + 1.0) + (a - 1.0) * c - r,
                ],
            ),
            Shape::HighShelf => (
                [
                    a * ((a + 1.0) + (a - 1.0) * c + r),
                    -2.0 * a * ((a - 1.0) + (a + 1.0) * c),
                    a * ((a + 1.0) + (a - 1.0) * c - r),
                ],
                [
                    (a + 1.0) - (a - 1.0) * c + r,
                    2.0 * ((a - 1.0) - (a + 1.0) * c),
                    (a + 1.0) - (a - 1.0) * c - r,
                ],
            ),
        };
        let (a1, a2) = (d[1] / d[0], d[2] / d[0]);
        if db == 0.0 {
            return [1.0, a1, a2, a1, a2];
        }
        [b[0] / d[0], b[1] / d[0], b[2] / d[0], a1, a2]
    }
}

/// The EQ. Build it off the real-time thread; `process` and the setters are `rt-critical`.
#[derive(Debug)]
pub struct Eq {
    channels: usize,
    bands: [Band; BANDS],
    /// Stored user values (kept while bypassed).
    gains_db: [f32; BANDS],
    preamp_db: f32,
    bypass: bool,
    /// Linear preamp gain: ramp, value for this segment's end, current and step.
    pre: Ramp,
    pre_target: f64,
    pre_c: f64,
    pre_d: f64,
    ramp_segs: u32,
    /// Frames into the current segment.
    seg: usize,
    /// Any coefficient moving in this segment.
    moving: bool,
    /// Skip all processing (everything at 0 dB, tails gone).
    idle: bool,
    /// TDF-II state per channel and band.
    state: Vec<[[f64; 2]; BANDS]>,
}

impl Eq {
    /// A flat EQ for `channels` channels at `sample_rate`. Allocates.
    pub fn new(sample_rate: u32, channels: usize) -> Self {
        let sr = f64::from(sample_rate.max(1));
        let bands = std::array::from_fn(|i| {
            let shape = match i {
                0 => Shape::LowShelf,
                9 => Shape::HighShelf,
                _ => Shape::Peak,
            };
            let w = 2.0 * PI * BAND_HZ[i] / sr;
            let alpha = match shape {
                Shape::Peak => w.sin() / (2.0 * PEAK_Q),
                _ => w.sin() / SQRT_2,
            };
            let mut b = Band {
                shape,
                cos: w.cos(),
                alpha,
                enabled: BAND_HZ[i] <= MAX_BAND_FRACTION * sr,
                gain: Ramp::new(0.0),
                applied: 0.0,
                c: IDENTITY,
                dc: [0.0; 5],
                target: IDENTITY,
            };
            b.c = b.coefs(0.0);
            b.target = b.c;
            b
        });
        Self {
            channels,
            bands,
            gains_db: [0.0; BANDS],
            preamp_db: 0.0,
            bypass: false,
            pre: Ramp::new(1.0),
            pre_target: 1.0,
            pre_c: 1.0,
            pre_d: 0.0,
            ramp_segs: ((RAMP_MS / 1000.0 * sr / SEG as f64) as u32).max(1),
            seg: 0,
            moving: false,
            idle: true,
            state: vec![[[0.0; 2]; BANDS]; channels],
        }
    }

    /// Set band `band` (0 = 31.5 Hz … 9 = 16 kHz) to `gain_db`, clamped to
    /// [`BAND_RANGE_DB`] and rounded to [`STEP_DB`]. Returns the stored value; NaN and an
    /// unknown band change nothing (an unknown band returns 0). `rt-critical`.
    pub fn set_band(&mut self, band: usize, gain_db: f32) -> f32 {
        let Some(&old) = self.gains_db.get(band) else {
            return 0.0;
        };
        let g = quantize(gain_db, BAND_RANGE_DB, old);
        self.gains_db[band] = g;
        self.retarget();
        g
    }

    /// Set all bands at once (as [`Eq::set_band`]). `rt-critical`.
    pub fn set_bands(&mut self, gains_db: &[f32; BANDS]) {
        for (g, &v) in self.gains_db.iter_mut().zip(gains_db) {
            *g = quantize(v, BAND_RANGE_DB, *g);
        }
        self.retarget();
    }

    /// Set the preamp, clamped to [`PREAMP_RANGE_DB`] and rounded to [`STEP_DB`]; NaN
    /// changes nothing. Returns the stored value. `rt-critical`.
    pub fn set_preamp(&mut self, db: f32) -> f32 {
        self.preamp_db = quantize(db, PREAMP_RANGE_DB, self.preamp_db);
        self.retarget();
        self.preamp_db
    }

    /// Load a preset's bands and preamp. `rt-critical`.
    pub fn apply_preset(&mut self, p: &Preset) {
        self.set_bands(&p.bands);
        self.set_preamp(p.preamp_db);
    }

    /// Bypass on or off; band values are kept (SPEC-DSP-011 AC3). `rt-critical`.
    pub fn set_bypass(&mut self, on: bool) {
        self.bypass = on;
        self.retarget();
    }

    /// Stored gain of `band` in dB (0 for an unknown band).
    pub fn band(&self, band: usize) -> f32 {
        self.gains_db.get(band).copied().unwrap_or(0.0)
    }

    /// Stored gains of all bands.
    pub fn bands(&self) -> [f32; BANDS] {
        self.gains_db
    }

    /// Stored preamp in dB.
    pub fn preamp_db(&self) -> f32 {
        self.preamp_db
    }

    /// Whether bypass is on.
    pub fn bypass(&self) -> bool {
        self.bypass
    }

    /// Whether `band` is below [`MAX_BAND_FRACTION`] of the rate and so takes effect.
    pub fn band_enabled(&self, band: usize) -> bool {
        self.bands.get(band).is_some_and(|b| b.enabled)
    }

    /// Zero the filter state of every channel; gains, ramps and their targets are kept.
    /// Use it when a channel that was not passed to `process` comes back (its state is
    /// stale), or after a seek. `rt-critical`.
    pub fn reset(&mut self) {
        self.state.fill([[0.0; 2]; BANDS]);
    }

    /// `rt-critical`. Filter non-interleaved audio in place: one slice per channel (up to
    /// the EQ's channel count), frames up to the shortest slice. Channels not passed keep
    /// their (stale) state: [`Eq::reset`] or crossfade before using them again.
    pub fn process(&mut self, bufs: &mut [&mut [f32]]) {
        let nch = self.channels.min(bufs.len());
        let frames = bufs[..nch].iter().map(|b| b.len()).min().unwrap_or(0);
        self.run(frames, |eq, k| {
            for (ch, buf) in bufs[..nch].iter_mut().enumerate() {
                buf[k] = eq.filter(ch, buf[k]);
            }
        });
    }

    /// `rt-critical`. Filter interleaved audio of the EQ's channel count in place.
    pub fn process_interleaved(&mut self, buf: &mut [f32]) {
        let nch = self.channels;
        if nch == 0 {
            return;
        }
        self.run(buf.len() / nch, |eq, k| {
            for (ch, x) in buf[k * nch..(k + 1) * nch].iter_mut().enumerate() {
                *x = eq.filter(ch, *x);
            }
        });
    }

    /// Walk `frames` frames on the segment grid, calling `body` per frame unless idle.
    fn run(&mut self, frames: usize, mut body: impl FnMut(&mut Self, usize)) {
        let mut f = 0;
        while f < frames {
            if self.seg == 0 {
                self.next_segment();
            }
            let n = (SEG - self.seg).min(frames - f);
            if !self.idle {
                for k in f..f + n {
                    if self.moving {
                        self.pre_c += self.pre_d;
                        for b in &mut self.bands {
                            for (c, d) in b.c.iter_mut().zip(b.dc) {
                                *c += d;
                            }
                        }
                    }
                    body(self, k);
                }
            }
            self.seg = (self.seg + n) % SEG;
            f += n;
        }
    }

    /// One sample of channel `ch` through the preamp and the bands.
    #[inline]
    fn filter(&mut self, ch: usize, x: f32) -> f32 {
        let st = &mut self.state[ch];
        let mut y = f64::from(x) * self.pre_c;
        for (b, s) in self.bands.iter().zip(st.iter_mut()) {
            let [b0, b1, b2, a1, a2] = b.c;
            let out = b0 * y + s[0];
            s[0] = b1 * y - a1 * out + s[1];
            s[1] = b2 * y - a2 * out;
            y = out;
        }
        if y.is_finite() {
            y as f32
        } else {
            *st = [[0.0; 2]; BANDS];
            0.0
        }
    }

    /// Segment boundary: land exactly on the last targets, sample the ramps, set up the
    /// per-frame steps and decide whether the EQ can idle.
    fn next_segment(&mut self) {
        let step = 1.0 / SEG as f64;
        let mut busy = false;
        self.moving = false;
        for b in &mut self.bands {
            b.c = b.target;
            b.gain.next();
            let g = b.gain.value();
            if g == b.applied {
                b.dc = [0.0; 5];
            } else {
                b.target = b.coefs(g);
                b.applied = g;
                for i in 0..5 {
                    b.dc[i] = (b.target[i] - b.c[i]) * step;
                }
                self.moving = true;
            }
            busy |= g != 0.0;
        }
        self.pre_c = self.pre_target;
        self.pre.next();
        self.pre_target = f64::from(self.pre.value());
        self.pre_d = (self.pre_target - self.pre_c) * step;
        self.moving |= self.pre_d != 0.0;
        busy |= self.moving || self.pre_target != 1.0 || self.pre_c != 1.0;
        let mut tail = false;
        for s in self.state.iter_mut().flatten().flatten() {
            if s.abs() < TINY {
                *s = 0.0;
            }
            tail |= s.abs() >= SETTLED;
        }
        self.idle = !busy && !tail;
        if self.idle {
            for s in self.state.iter_mut().flatten().flatten() {
                *s = 0.0;
            }
        }
    }

    /// Settle on the targets with no glide (coefficients and preamp jump there). Only
    /// before any output: a chain calls it until its first frame, so a new chain (a seek,
    /// an export) starts with the settings instead of gliding from flat. `rt-critical`.
    pub(crate) fn snap(&mut self) {
        for b in &mut self.bands {
            b.gain.snap();
            b.applied = b.gain.value();
            b.c = b.coefs(b.applied);
            b.target = b.c;
            b.dc = [0.0; 5];
        }
        self.pre.snap();
        self.pre_target = f64::from(self.pre.value());
        (self.pre_c, self.pre_d) = (self.pre_target, 0.0);
        (self.seg, self.moving) = (0, false);
    }

    /// Point every ramp at its effective target.
    fn retarget(&mut self) {
        let len = self.ramp_segs;
        for (b, &g) in self.bands.iter_mut().zip(&self.gains_db) {
            let t = if self.bypass || !b.enabled { 0.0 } else { g };
            b.gain.set(t, len);
        }
        let pre = if self.bypass {
            1.0
        } else {
            10f32.powf(self.preamp_db / 20.0)
        };
        self.pre.set(pre, len);
    }
}

/// Clamp to `range` and round to [`STEP_DB`]; NaN keeps `old`.
fn quantize(db: f32, range: (f32, f32), old: f32) -> f32 {
    if db.is_nan() {
        return old;
    }
    ((db.clamp(range.0, range.1) / STEP_DB).round() * STEP_DB).clamp(range.0, range.1) + 0.0
}

/// Auto preamp (SPEC-DSP-012 AC3): −0.5 × the largest positive band gain, rounded to
/// [`STEP_DB`] (half steps away from zero) and within [`PREAMP_RANGE_DB`]; 0 if no band
/// is boosted.
pub fn auto_preamp_db(bands: &[f32; BANDS]) -> f32 {
    let max = bands
        .iter()
        .copied()
        .filter(|g| g.is_finite())
        .fold(0.0f32, f32::max);
    quantize(-0.5 * max, PREAMP_RANGE_DB, 0.0)
}

/// The band nearest to `freq_hz` on a log scale (SPEC-DSP-012 AC4), for the CLI list
/// `"60:+3,1k:-2"`. `None` for a non-finite or non-positive frequency.
pub fn nearest_band(freq_hz: f64) -> Option<usize> {
    if !(freq_hz.is_finite() && freq_hz > 0.0) {
        return None;
    }
    let d = |i: usize| (freq_hz / BAND_HZ[i]).log2().abs();
    (0..BANDS).min_by(|&a, &b| d(a).total_cmp(&d(b)))
}

/// A built-in preset (SPEC-DSP-012 AC1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preset {
    /// Key for the CLI (`--eq-preset KEY`) and the config.
    pub key: &'static str,
    /// Name shown in the UI.
    pub name: &'static str,
    /// dB per band, 31.5 Hz → 16 kHz.
    pub bands: [f32; BANDS],
    pub preamp_db: f32,
}

/// The six built-in presets (SPEC-DSP-012 AC1).
pub const PRESETS: [Preset; 6] = [
    Preset {
        key: "flat",
        name: "Flat",
        bands: [0.0; BANDS],
        preamp_db: 0.0,
    },
    Preset {
        key: "bass-boost",
        name: "Bass boost",
        bands: [6.0, 6.0, 4.0, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        preamp_db: 0.0,
    },
    Preset {
        key: "bass-cut",
        name: "Bass cut",
        bands: [-12.0, -12.0, -9.0, -6.0, -2.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        preamp_db: 0.0,
    },
    Preset {
        key: "guitar-presence",
        name: "Guitar presence",
        bands: [0.0, 0.0, -2.0, 0.0, 0.0, 2.0, 4.0, 4.0, 1.0, 0.0],
        preamp_db: 0.0,
    },
    Preset {
        key: "vocal-cut",
        name: "Vocal cut",
        bands: [0.0, 0.0, 0.0, 0.0, -3.0, -6.0, -6.0, -3.0, 0.0, 0.0],
        preamp_db: 0.0,
    },
    Preset {
        key: "bass-focus",
        name: "Bass focus",
        bands: [3.0, 6.0, 6.0, 3.0, -3.0, -6.0, -6.0, -6.0, -6.0, -6.0],
        preamp_db: -6.0,
    },
];

/// The built-in preset with this key (ASCII case-insensitive).
pub fn preset(key: &str) -> Option<&'static Preset> {
    PRESETS.iter().find(|p| p.key.eq_ignore_ascii_case(key))
}
