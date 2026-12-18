// SPDX-License-Identifier: GPL-3.0-or-later
//! The stem mixer (SPEC-DSP-041 AC4/AC5; SPEC-DSP-001 stage 2): decode → **stem mixer** →
//! loop reader → … It sums N decoded stems (any N ≥ 1, never assumed to be four) held as
//! 16-bit interleaved PCM, each with gain, mute and solo, into one interleaved stream that
//! feeds the normal chain with one stretcher. Loop crossfades and seeks happen on the mixed
//! signal: wrap it in a [`LoopReader`](crate::LoopReader).
//!
//! **No clipping here:** the sum may exceed ±1.0 (four loud stems at 0 dB, or +6 dB gains);
//! the limiter at the end of the chain (or its hard clamp) handles it, so the neutral mix
//! equals the plain sum of the stems.
//!
//! Every gain change (gain, mute, solo) glides over [`STEM_RAMP_MS`] with the raised-cosine
//! ramp of SPEC-DSP-002. Ramps count frames read, so a loop wrap (which
//! reads the X ≤ 20 ms crossfade frames twice) can shorten a ramp to no less than 10 ms of
//! output.
//!
//! The samples live in a [`StemPcm`]: shared, immutable buffers (one `Arc<[i16]>` per
//! stem), so live playback and an export mix the same stems without a second copy.

use std::fmt;
use std::sync::Arc;

use crate::chain::{Source, SourceRead};
use crate::loop_reader::SeekSource;
use crate::ramp::Ramp;

/// Length of every stem gain glide (≥ 10 ms by SPEC-DSP-041 AC4, ≤ 20 ms by SPEC-DSP-002).
pub const STEM_RAMP_MS: f64 = 20.0;
/// Highest stem gain (SPEC-DSP-041 AC4); the lowest is `f32::NEG_INFINITY` (silent).
pub const MAX_STEM_GAIN_DB: f32 = 6.0;

/// One 16-bit step as a sample value: i16 `s` plays as `s / 32768`.
const SCALE: f32 = 1.0 / 32_768.0;

/// Why [`StemMix::new`] refused its stems.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StemMixError {
    /// No stems at all.
    NoStems,
    /// `channels` is 0 or `sample_rate` is 0.
    InvalidConfig,
    /// This stem's length is not a whole number of frames.
    PartialFrame { stem: usize },
    /// This stem's length differs from stem 0's.
    LengthMismatch { stem: usize },
    /// [`StemPcm::nested`] got a different number of names than stems.
    NameCount,
}

impl fmt::Display for StemMixError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoStems => write!(f, "no stems to mix"),
            Self::InvalidConfig => write!(f, "stem mix needs channels > 0 and a sample rate"),
            Self::PartialFrame { stem } => write!(f, "stem {stem} ends in a partial frame"),
            Self::LengthMismatch { stem } => write!(f, "stem {stem} differs in length"),
            Self::NameCount => write!(f, "one name per stem is needed"),
        }
    }
}

impl std::error::Error for StemMixError {}

/// A song's stems as 16-bit interleaved PCM: shared and immutable (one `Arc<[i16]>` per
/// stem), checked to share rate, channels and length. A clone, and every [`StemMix`] built
/// with [`StemMix::from_pcm`], shares the buffers: no sample is copied. Build it off the
/// real-time thread.
#[derive(Clone)]
pub struct StemPcm {
    stems: Arc<[Arc<[i16]>]>,
    /// Parent index per stem (nested names, ADR 0011); all `None` unless [`StemPcm::nested`].
    parents: Arc<[Option<usize>]>,
    channels: usize,
    rate: u32,
    frames: u64,
}

impl StemPcm {
    /// `stems`: interleaved 16-bit, `channels` per frame, all the same length. Copies each
    /// buffer once into its shared one. Allocates.
    ///
    /// # Errors
    /// No stems, `channels`/`sample_rate` 0, a partial frame or unequal lengths.
    pub fn new(
        stems: Vec<Vec<i16>>,
        sample_rate: u32,
        channels: usize,
    ) -> Result<Self, StemMixError> {
        let stems = stems.into_iter().map(Arc::from).collect();
        Self::shared(stems, sample_rate, channels)
    }

    /// From f32 stems: each sample becomes `round(x × 32768)` clipped to the i16 range
    /// (non-finite → 0), written straight into the shared buffers. Allocates.
    ///
    /// # Errors
    /// As [`StemPcm::new`].
    pub fn from_f32(
        stems: &[&[f32]],
        sample_rate: u32,
        channels: usize,
    ) -> Result<Self, StemMixError> {
        let to_i16 = |x: f32| {
            if x.is_finite() {
                (x * 32_768.0).round().clamp(-32_768.0, 32_767.0) as i16
            } else {
                0
            }
        };
        let stems = stems
            .iter()
            .map(|s| s.iter().map(|&x| to_i16(x)).collect())
            .collect();
        Self::shared(stems, sample_rate, channels)
    }

    fn shared(
        stems: Arc<[Arc<[i16]>]>,
        sample_rate: u32,
        channels: usize,
    ) -> Result<Self, StemMixError> {
        if channels == 0 || sample_rate == 0 {
            return Err(StemMixError::InvalidConfig);
        }
        let len = stems.first().ok_or(StemMixError::NoStems)?.len();
        for (i, s) in stems.iter().enumerate() {
            if s.len() % channels != 0 {
                return Err(StemMixError::PartialFrame { stem: i });
            }
            if s.len() != len {
                return Err(StemMixError::LengthMismatch { stem: i });
            }
        }
        Ok(Self {
            parents: vec![None; stems.len()].into(),
            stems,
            channels,
            rate: sample_rate,
            frames: (len / channels) as u64,
        })
    }

    /// Number of stems.
    pub fn stems(&self) -> usize {
        self.stems.len()
    }

    /// The same buffers with the stems named `names` (in order): a `<parent>/<child>` name
    /// whose parent is loaded nests under it (ADR 0011), so its parent is not summed while it
    /// is there ([`lento_types::resolve_nested`], applied by whoever sets the levels: the
    /// engine's control thread and the export). Allocates.
    ///
    /// # Errors
    /// [`StemMixError::NameCount`] when `names` does not have one name per stem.
    pub fn nested<S: AsRef<str>>(mut self, names: &[S]) -> Result<Self, StemMixError> {
        if names.len() != self.stems.len() {
            return Err(StemMixError::NameCount);
        }
        self.parents = lento_types::stem_parents(names).into();
        Ok(self)
    }

    /// Parent index of each stem (all `None` for flat names).
    pub fn parents(&self) -> &[Option<usize>] {
        &self.parents
    }

    /// The levels to play for `levels` (one per stem, as the user set them): the nested-stem
    /// rule applied with [`parents`](Self::parents). Allocates.
    pub fn resolve(&self, levels: &[lento_types::StemLevel]) -> Vec<lento_types::StemLevel> {
        lento_types::resolve_nested(levels, &self.parents)
    }

    /// The interleaved samples of `stem` (`None`: no such stem).
    pub fn samples(&self, stem: usize) -> Option<&[i16]> {
        self.stems.get(stem).map(|s| &s[..])
    }

    /// Interleaved channels per frame.
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Sample rate.
    pub fn sample_rate(&self) -> u32 {
        self.rate
    }

    /// Length in frames.
    pub fn frames(&self) -> u64 {
        self.frames
    }
}

impl fmt::Debug for StemPcm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StemPcm")
            .field("stems", &self.stems.len())
            .field("channels", &self.channels)
            .field("rate", &self.rate)
            .field("frames", &self.frames)
            .finish()
    }
}

/// One stem: its PCM (shared) and its mix settings.
#[derive(Debug)]
struct Stem {
    pcm: Arc<[i16]>,
    gain_db: f32,
    muted: bool,
    soloed: bool,
    /// Linear gain actually applied, gliding to the effective target.
    ramp: Ramp,
}

/// A [`SeekSource`] mixing N stems of equal rate, channels and length. Build it off the
/// real-time thread ([`StemMix::from_pcm`] shares the buffers of a [`StemPcm`];
/// [`StemMix::new`] and [`StemMix::from_f32`] build the `StemPcm` first); `read`, `seek` and
/// every setter are `rt-critical` (no allocation, locks or panics; the per-stem state is
/// allocated once in the constructor). It holds references to the shared buffers: drop it
/// off the real-time thread, as it may hold the last one. In the chain reach the setters
/// with `chain.source_mut().inner_mut()` (the chain's source is a `LoopReader<StemMix>`).
///
/// Effective gain of a stem: if any stem is soloed, a soloed stem plays at its gain and the
/// others are silent (solo overrides mute); otherwise an unmuted stem plays at its gain.
/// Settings made before the first `read` apply at once (no glide from 0 dB).
#[derive(Debug)]
pub struct StemMix {
    stems: Box<[Stem]>,
    channels: usize,
    rate: u32,
    frames: u64,
    /// Song frame read next.
    pos: u64,
    ramp_len: u32,
    started: bool,
}

impl StemMix {
    /// A neutral mix of `pcm` that shares its buffers: no sample is copied. Allocates the
    /// per-stem state: call it off the real-time thread.
    pub fn from_pcm(pcm: &StemPcm) -> Self {
        let ramp_len = (STEM_RAMP_MS / 1000.0 * f64::from(pcm.rate))
            .round()
            .max(1.0) as u32;
        let stems = pcm
            .stems
            .iter()
            .map(|p| Stem {
                pcm: Arc::clone(p),
                gain_db: 0.0,
                muted: false,
                soloed: false,
                ramp: Ramp::new(1.0),
            })
            .collect();
        Self {
            stems,
            channels: pcm.channels,
            rate: pcm.rate,
            frames: pcm.frames,
            pos: 0,
            ramp_len,
            started: false,
        }
    }

    /// Mix `stems` (interleaved 16-bit, `channels` per frame, all the same length):
    /// [`StemPcm::new`], then [`StemMix::from_pcm`]. Allocates: call it off the real-time
    /// thread.
    ///
    /// # Errors
    /// No stems, `channels`/`sample_rate` 0, a partial frame or unequal lengths.
    pub fn new(
        stems: Vec<Vec<i16>>,
        sample_rate: u32,
        channels: usize,
    ) -> Result<Self, StemMixError> {
        StemPcm::new(stems, sample_rate, channels).map(|p| Self::from_pcm(&p))
    }

    /// [`StemPcm::from_f32`] (`round(x × 32768)` clipped to i16, non-finite → 0), then
    /// [`StemMix::from_pcm`]. Allocates.
    ///
    /// # Errors
    /// As [`StemMix::new`].
    pub fn from_f32(
        stems: &[&[f32]],
        sample_rate: u32,
        channels: usize,
    ) -> Result<Self, StemMixError> {
        StemPcm::from_f32(stems, sample_rate, channels).map(|p| Self::from_pcm(&p))
    }

    /// Whether this mix reads the very buffers of `pcm` (shared, not copied).
    pub fn shares(&self, pcm: &StemPcm) -> bool {
        self.stems.len() == pcm.stems.len()
            && self
                .stems
                .iter()
                .zip(pcm.stems.iter())
                .all(|(s, p)| Arc::ptr_eq(&s.pcm, p))
    }

    /// Number of stems.
    pub fn stems(&self) -> usize {
        self.stems.len()
    }

    /// Interleaved channels per frame.
    pub fn channels(&self) -> usize {
        self.channels
    }

    /// Sample rate given at construction.
    pub fn sample_rate(&self) -> u32 {
        self.rate
    }

    /// Length in frames.
    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// Song frame read next.
    pub fn position(&self) -> u64 {
        self.pos
    }

    /// `rt-critical`. Gain of `stem` in dB, clamped to ≤ [`MAX_STEM_GAIN_DB`]
    /// (`NEG_INFINITY` is silence); NaN is ignored. Returns the stored value, `None` if
    /// there is no such stem.
    pub fn set_gain_db(&mut self, stem: usize, db: f32) -> Option<f32> {
        let s = self.stems.get_mut(stem)?;
        if !db.is_nan() {
            s.gain_db = db.min(MAX_STEM_GAIN_DB);
            self.retarget();
        }
        Some(self.stems[stem].gain_db)
    }

    /// `rt-critical`. Mute or unmute `stem` (ignored if there is no such stem).
    pub fn set_mute(&mut self, stem: usize, muted: bool) {
        if let Some(s) = self.stems.get_mut(stem) {
            s.muted = muted;
            self.retarget();
        }
    }

    /// `rt-critical`. Solo or unsolo `stem` (ignored if there is no such stem).
    pub fn set_solo(&mut self, stem: usize, soloed: bool) {
        if let Some(s) = self.stems.get_mut(stem) {
            s.soloed = soloed;
            self.retarget();
        }
    }

    /// Stored gain of `stem` in dB.
    pub fn gain_db(&self, stem: usize) -> Option<f32> {
        self.stems.get(stem).map(|s| s.gain_db)
    }

    /// Whether `stem` is muted (false if there is no such stem).
    pub fn muted(&self, stem: usize) -> bool {
        self.stems.get(stem).is_some_and(|s| s.muted)
    }

    /// Whether `stem` is soloed (false if there is no such stem).
    pub fn soloed(&self, stem: usize) -> bool {
        self.stems.get(stem).is_some_and(|s| s.soloed)
    }

    /// `rt-critical`. Point every stem's ramp at its effective gain (solo, then mute).
    fn retarget(&mut self) {
        let any_solo = self.stems.iter().any(|s| s.soloed);
        for s in &mut self.stems {
            let plays = if any_solo { s.soloed } else { !s.muted };
            // Below -150 dB is silence: keeps the per-sample gain out of the denormal range.
            let target = if plays && s.gain_db > -150.0 {
                10f32.powf(s.gain_db / 20.0)
            } else {
                0.0
            };
            s.ramp.set(target, self.ramp_len);
            if !self.started {
                s.ramp.snap();
            }
        }
    }
}

impl Source for StemMix {
    /// `rt-critical`. Sum of the stems at their (gliding) gains; never clipped.
    fn read(&mut self, out: &mut [f32]) -> SourceRead {
        let ch = self.channels;
        if self.pos >= self.frames {
            return SourceRead::End;
        }
        let n = (out.len() / ch).min((self.frames - self.pos) as usize);
        if n == 0 {
            return SourceRead::NotReady;
        }
        self.started = true;
        let out = &mut out[..n * ch];
        out.fill(0.0);
        let at = self.pos as usize * ch;
        for s in &mut self.stems {
            let pcm = &s.pcm[at..at + n * ch];
            if s.ramp.settled() {
                let g = s.ramp.value() * SCALE;
                if g != 0.0 {
                    for (o, &x) in out.iter_mut().zip(pcm) {
                        *o += f32::from(x) * g;
                    }
                }
            } else {
                for (of, xf) in out.chunks_exact_mut(ch).zip(pcm.chunks_exact(ch)) {
                    let g = s.ramp.next() * SCALE;
                    for (o, &x) in of.iter_mut().zip(xf) {
                        *o += f32::from(x) * g;
                    }
                }
            }
        }
        self.pos += n as u64;
        SourceRead::Frames(n)
    }
}

impl SeekSource for StemMix {
    /// `rt-critical`. Continue at `frame` (past the end: the next read ends). Gain glides
    /// under way go on.
    fn seek(&mut self, frame: u64) {
        self.pos = frame.min(self.frames);
    }
}
