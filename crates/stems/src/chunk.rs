// SPDX-License-Identifier: GPL-3.0-or-later
//! Model-independent chunking for segment-based separators (ADR 0008): whole-track
//! normalisation, overlapping segments, triangular weights (as demucs `apply_model`) and
//! overlap-add. Generic over the channel and source count; no ONNX Runtime needed.

use std::sync::atomic::{AtomicBool, Ordering};

use crate::StemError;

/// HTDemucs training segment: 7.8 s at 44.1 kHz.
pub const HTDEMUCS_SEGMENT: usize = 343_980;
/// Overlap between consecutive segments (demucs default).
pub const DEFAULT_OVERLAP: f32 = 0.25;

/// One segment handed to the model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment {
    /// 0-based index and total number of segments.
    pub index: usize,
    pub count: usize,
    /// First input frame and number of valid frames (the rest of the buffer is zero padding).
    pub start: usize,
    pub len: usize,
}

/// Segment start frames for `frames` input frames: stride `(1 - overlap) * segment`, the last
/// segment reaches the end. Always at least one segment (also for 0 or 1 frames).
pub fn segment_starts(frames: usize, segment: usize, overlap: f32) -> Vec<usize> {
    let stride = stride(segment, overlap);
    let count = frames.saturating_sub(segment).div_ceil(stride) + 1;
    (0..count).map(|i| i * stride).collect()
}

fn stride(segment: usize, overlap: f32) -> usize {
    (((1.0 - overlap.clamp(0.0, 0.99)) * segment as f32) as usize).max(1)
}

/// Triangular weights of length `segment` as in demucs `apply_model`: `1..=S/2` rising, then
/// falling to 1, divided by the maximum. Every weight is > 0.
pub fn triangular_weights(segment: usize) -> Vec<f32> {
    let w: Vec<f32> = (0..segment)
        .map(|i| if i < segment / 2 { i + 1 } else { segment - i } as f32)
        .collect();
    let max = w.iter().copied().fold(f32::MIN_POSITIVE, f32::max);
    w.into_iter().map(|x| x / max).collect()
}

/// Mean and standard deviation (n - 1) of the mono mix, as the demucs CLI normalises.
fn mono_mean_std(mix: &[f32], channels: usize) -> (f32, f32) {
    let frames = mix.len() / channels;
    if frames == 0 {
        return (0.0, 1.0);
    }
    let mono = |f: usize| {
        mix[f * channels..(f + 1) * channels]
            .iter()
            .map(|&x| f64::from(x))
            .sum::<f64>()
            / channels as f64
    };
    let mean = (0..frames).map(mono).sum::<f64>() / frames as f64;
    let var =
        (0..frames).map(|f| (mono(f) - mean).powi(2)).sum::<f64>() / (frames.max(2) - 1) as f64;
    (mean as f32, (var.sqrt() as f32).max(1e-8))
}

/// Separate interleaved `mix` (`channels` channels) with a segment `model`.
///
/// The model gets a planar `[channels][segment]` buffer, normalised by the whole track's mono
/// mean and standard deviation and zero padded past [`Segment::len`]; it returns a planar
/// `[sources][channels][segment]` buffer. Outputs are weighted with [`triangular_weights`],
/// overlap-added, divided by the weight sum and denormalised (`x * std + mean / sources`, so
/// the stems sum to the input; demucs adds the full mean to every stem, a negligible
/// difference for music). Returns one interleaved buffer per source, each `mix.len()` long.
///
/// Calls `progress` after every segment and polls `cancel` before each one.
#[allow(clippy::too_many_arguments)]
pub fn separate_chunked(
    mix: &[f32],
    channels: usize,
    sources: usize,
    segment: usize,
    overlap: f32,
    progress: &dyn Fn(f32),
    cancel: &AtomicBool,
    model: &mut dyn FnMut(Segment, Vec<f32>) -> Result<Vec<f32>, StemError>,
) -> Result<Vec<Vec<f32>>, StemError> {
    if channels == 0 || sources == 0 || segment == 0 || !mix.len().is_multiple_of(channels) {
        return Err(StemError::Model("invalid chunking parameters".into()));
    }
    let frames = mix.len() / channels;
    if frames == 0 {
        progress(1.0);
        return Ok(vec![Vec::new(); sources]);
    }
    let (mean, std) = mono_mean_std(mix, channels);
    let weights = triangular_weights(segment);
    let starts = segment_starts(frames, segment, overlap);
    let mut out = vec![vec![0.0f32; mix.len()]; sources];
    let mut wsum = vec![0.0f32; frames];
    for (index, &start) in starts.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Err(StemError::Cancelled);
        }
        let len = frames.saturating_sub(start).min(segment);
        let mut buf = vec![0.0f32; channels * segment];
        for c in 0..channels {
            for i in 0..len {
                buf[c * segment + i] = (mix[(start + i) * channels + c] - mean) / std;
            }
        }
        let seg = Segment {
            index,
            count: starts.len(),
            start,
            len,
        };
        let y = model(seg, buf)?;
        if y.len() != sources * channels * segment {
            return Err(StemError::Model(format!(
                "model returned {} values, expected {sources} sources x {channels} channels x {segment}",
                y.len()
            )));
        }
        for (k, stem) in out.iter_mut().enumerate() {
            for c in 0..channels {
                let base = (k * channels + c) * segment;
                for i in 0..len {
                    stem[(start + i) * channels + c] += y[base + i] * weights[i];
                }
            }
        }
        for i in 0..len {
            wsum[start + i] += weights[i];
        }
        progress((index + 1) as f32 / starts.len() as f32);
    }
    let offset = mean / sources as f32;
    for stem in &mut out {
        for (f, frame) in stem.chunks_exact_mut(channels).enumerate() {
            for x in frame {
                *x = *x / wsum[f] * std + offset;
            }
        }
    }
    Ok(out)
}
