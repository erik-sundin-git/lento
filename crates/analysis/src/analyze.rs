// SPDX-License-Identifier: GPL-3.0-or-later
//! `analyze`: tempo, beats, downbeat, meter and key of a decoded song.

use crate::stft::Progress;
use crate::{beats, downbeat, key, onset, tempo};

/// Bumped on any change that can alter results (cached analyses of an older version are
/// recomputed).
pub const ALGO_VERSION: u32 = 1;

/// Songs quieter than this peak level (about -80 dBFS) count as silence.
const SILENCE: f32 = 1e-4;

/// What to detect.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// Lowest tempo considered (BPM).
    pub bpm_min: f64,
    /// Highest tempo considered (BPM). A range that is not `0 < bpm_min < bpm_max` (finite) gives no tempo.
    pub bpm_max: f64,
    /// Run key detection.
    pub detect_key: bool,
    /// Beats per bar; `None` chooses 3 or 4 (4 on a tie).
    pub beats_per_bar: Option<u8>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            bpm_min: 60.0,
            bpm_max: 200.0,
            detect_key: true,
            beats_per_bar: None,
        }
    }
}

/// Constant-tempo fit of the detected beats.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Tempo {
    /// Beats per minute of the original song.
    pub bpm: f64,
    /// Source time (seconds) of the first detected beat on the fitted line.
    pub first_beat_s: f64,
    /// 0..1: pulse strength times how well a constant tempo fits.
    pub confidence: f32,
}

/// Major or minor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Major,
    Minor,
}

/// Global key of the song.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Key {
    /// Pitch class of the tonic, 0 = C .. 11 = B.
    pub tonic: u8,
    pub mode: Mode,
    /// 0..1: profile correlation times the margin over the runner-up key.
    pub confidence: f32,
}

impl Key {
    /// "C major", "F# minor" (sharps only; display code may spell flats).
    pub fn name(&self) -> String {
        const NAMES: [&str; 12] = [
            "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
        ];
        let mode = match self.mode {
            Mode::Major => "major",
            Mode::Minor => "minor",
        };
        format!("{} {mode}", NAMES[self.tonic as usize % 12])
    }
}

/// Result of [`analyze`]. All times are seconds of the original song.
#[derive(Debug, Clone, PartialEq)]
pub struct Analysis {
    /// [`ALGO_VERSION`] that produced this.
    pub algo_version: u32,
    /// `None`: silence, too short, or no usable pulse.
    pub tempo: Option<Tempo>,
    /// Detected beat times, ascending (follow the audio, unlike the fitted line).
    pub beats: Vec<f64>,
    /// Time of a bar's first beat (one of `beats`).
    pub downbeat_s: Option<f64>,
    /// 3 or 4 when detected, or the configured value.
    pub beats_per_bar: u8,
    /// `None`: no tonal content or key detection off.
    pub key: Option<Key>,
}

/// The progress callback returned `false`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cancelled;

impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("analysis cancelled")
    }
}

impl std::error::Error for Cancelled {}

/// Analyses interleaved PCM (`channels` channels at `sample_rate`). Pure and deterministic;
/// allocates freely, so never call it on a real-time thread. `progress` gets 0..1 (rising,
/// last call 1.0) and cancels by returning `false`.
pub fn analyze(
    samples: &[f32],
    channels: usize,
    sample_rate: u32,
    cfg: &Config,
    progress: &mut dyn FnMut(f32) -> bool,
) -> Result<Analysis, Cancelled> {
    let mut prog = Progress {
        cb: progress,
        lo: 0.0,
        hi: 0.0,
    };
    prog.at(0.0)?;
    let meter = cfg.beats_per_bar.unwrap_or(4).max(1);
    let mut out = Analysis {
        algo_version: ALGO_VERSION,
        tempo: None,
        beats: Vec::new(),
        downbeat_s: None,
        beats_per_bar: meter,
        key: None,
    };
    let mono = mono(samples, channels);
    if sample_rate < 4_000 || mono.iter().all(|v| v.abs() < SILENCE) {
        prog.stage(1.0, 1.0);
        prog.at(1.0)?;
        return Ok(out);
    }

    prog.stage(0.02, if cfg.detect_key { 0.6 } else { 0.95 });
    let on = onset::onsets(&mono, sample_rate, &mut prog)?;
    // Frame t is centred on t / fps; measured onset bias on clicks is about -2 ms, so no
    // correction is applied.
    let to_s = |f: f64| f / on.fps;
    if let Some(est) = tempo::estimate(&on.env, on.fps, cfg.bpm_min, cfg.bpm_max) {
        let beat_frames = beats::track(&on.env, est.period, on.fps);
        let times: Vec<f64> = beat_frames.iter().map(|&f| to_s(f)).collect();
        if let Some((period_s, first, resid)) = beats::fit_line(&times, est.period / on.fps) {
            let fit = (1.0 - resid / (0.25 * period_s)).clamp(0.0, 1.0);
            out.tempo = Some(Tempo {
                bpm: 60.0 / period_s,
                first_beat_s: first,
                confidence: (est.strength * fit) as f32,
            });
            let (i, m) = downbeat::find(&on, &beat_frames, cfg.beats_per_bar);
            out.downbeat_s = times.get(i).copied();
            out.beats_per_bar = m;
            out.beats = times;
        }
    }
    drop(on);

    if cfg.detect_key {
        prog.stage(0.6, 1.0);
        out.key = key::detect(&mono, sample_rate, &mut prog)?;
    }
    prog.stage(1.0, 1.0);
    prog.at(1.0)?;
    Ok(out)
}

/// Channel mean; non-finite samples count as 0.
fn mono(samples: &[f32], channels: usize) -> Vec<f32> {
    if channels == 0 {
        return Vec::new();
    }
    let g = 1.0 / channels as f32;
    samples
        .chunks_exact(channels)
        .map(|f| {
            f.iter()
                .map(|v| if v.is_finite() { *v } else { 0.0 })
                .sum::<f32>()
                * g
        })
        .collect()
}
