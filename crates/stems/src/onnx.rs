// SPDX-License-Identifier: GPL-3.0-or-later
//! Built-in HTDemucs backend (ADR 0008): an ONNX graph run by `ort` on the system onnxruntime
//! (loaded at run time). Graph contract: input `[1, 2, N]` f32, output `[1, S, 2, N]` with the
//! sources in [`ModelInfo::stem_names`] order; STFT/iSTFT are inside the graph.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, mpsc};
use std::time::{Duration, Instant};

use lento_decode::Pcm;
use lento_dsp::resample::resample_chunked;
use ort::environment::Environment;
use ort::session::builder::GraphOptimizationLevel;
use ort::session::{RunOptions, Session};
use ort::value::Tensor;

use crate::chunk::{DEFAULT_OVERLAP, HTDEMUCS_SEGMENT, Segment, separate_chunked};
use crate::{ModelInfo, Stem, StemAudio, StemError, StemName, StemSeparator, Stems};

/// Sample rate the HTDemucs graphs are trained on. Other source rates are resampled to it and
/// the stems back (`to_model_rate` / `from_model_rate`).
pub const MODEL_RATE: u32 = 44_100;
/// Default intra-op threads (ADR 0008: faster and less RAM than the runtime default).
pub const DEFAULT_THREADS: usize = 4;
/// How often progress is reported and `cancel` polled while one segment runs.
const TICK: Duration = Duration::from_millis(250);
/// How often `cancel` alone is polled while a segment runs, so the run is terminated within
/// tens of milliseconds instead of up to one [`TICK`].
const CANCEL_POLL: Duration = Duration::from_millis(20);
/// Progress estimate for the first segment, before one has been timed.
const FIRST_SEGMENT_GUESS: Duration = Duration::from_secs(5);

fn unavailable(what: impl std::fmt::Display) -> StemError {
    StemError::Unavailable(what.to_string())
}

fn model_err(e: impl std::fmt::Display) -> StemError {
    StemError::Model(e.to_string())
}

/// The onnxruntime library `ort` loads: `$ORT_DYLIB_PATH`, else `libonnxruntime.so`
/// (`.dylib`, `.dll`) from the dynamic loader's search path.
pub fn default_library_path() -> PathBuf {
    match std::env::var_os("ORT_DYLIB_PATH") {
        Some(p) if !p.is_empty() => PathBuf::from(p),
        _ => PathBuf::from(format!(
            "{}onnxruntime{}",
            std::env::consts::DLL_PREFIX,
            std::env::consts::DLL_SUFFIX
        )),
    }
}

/// The process-wide ONNX Runtime environment: `ort` allows only one per process, ever, so it is
/// built on first success and shared by every separator.
fn environment(library: &Path) -> Result<Environment, StemError> {
    static ENV: Mutex<Option<Environment>> = Mutex::new(None);
    let mut env = ENV
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(e) = env.as_ref() {
        return Ok(e.clone());
    }
    let built = ort::init_from(library)
        .map_err(|e| unavailable(format_args!("cannot load onnxruntime: {e}")))?
        .with_name("lento-stems")
        .build()
        .map_err(|e| unavailable(format_args!("onnxruntime: {e}")))?;
    *env = Some(built.clone());
    Ok(built)
}

/// HTDemucs (or any graph with the same contract) through ONNX Runtime.
pub struct OnnxSeparator {
    info: &'static ModelInfo,
    session: Session,
    in_name: String,
    out_name: String,
    /// Wall time of the last segment, for progress between segments.
    last_segment: Option<Duration>,
}

impl std::fmt::Debug for OnnxSeparator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OnnxSeparator")
            .field("model", &self.info.id)
            .finish_non_exhaustive()
    }
}

impl OnnxSeparator {
    /// Load `model_path` (the graph of `info`) with the [`default_library_path`] runtime and
    /// [`DEFAULT_THREADS`] threads.
    pub fn new(info: &'static ModelInfo, model_path: &Path) -> Result<Self, StemError> {
        Self::with_library(&default_library_path(), info, model_path, DEFAULT_THREADS)
    }

    /// As [`OnnxSeparator::new`] with an explicit onnxruntime library and thread count.
    /// A missing model file, a missing or too old library, or a graph that does not load gives
    /// [`StemError::Unavailable`]. The library is loaded once per process: after the first
    /// success, later `library` paths are ignored.
    pub fn with_library(
        library: &Path,
        info: &'static ModelInfo,
        model_path: &Path,
        threads: usize,
    ) -> Result<Self, StemError> {
        if !model_path.is_file() {
            return Err(unavailable(format_args!(
                "model {} not found at {} (download it first)",
                info.id,
                model_path.display()
            )));
        }
        let env = environment(library)?;
        let load = |e: &dyn std::fmt::Display| {
            unavailable(format_args!(
                "cannot load model {} from {}: {e}",
                info.id,
                model_path.display()
            ))
        };
        let session = Session::builder(&env)
            .and_then(|b| Ok(b.with_intra_threads(threads.max(1))?))
            .and_then(|b| Ok(b.with_memory_pattern(false)?))
            .and_then(|b| Ok(b.with_optimization_level(GraphOptimizationLevel::Level1)?))
            .map_err(|e| load(&e))?
            .commit_from_file(model_path)
            .map_err(|e| load(&e))?;
        let (Some(input), Some(output)) = (session.inputs().first(), session.outputs().first())
        else {
            return Err(load(&"graph has no input or output"));
        };
        let (in_name, out_name) = (input.name().to_owned(), output.name().to_owned());
        Ok(Self {
            info,
            session,
            in_name,
            out_name,
            last_segment: None,
        })
    }

    /// Run one segment on a helper thread; report interpolated progress in
    /// `[lo, hi)` and poll `cancel` every [`CANCEL_POLL`], terminating the run when it is set.
    fn infer(
        &mut self,
        seg: Segment,
        input: Vec<f32>,
        progress: &dyn Fn(f32),
        cancel: &AtomicBool,
    ) -> Result<Vec<f32>, StemError> {
        let channels = input.len() / HTDEMUCS_SEGMENT;
        let sources = self.info.stem_names.len();
        let opts = RunOptions::new().map_err(model_err)?;
        let (lo, hi) = (
            seg.index as f32 / seg.count as f32,
            (seg.index + 1) as f32 / seg.count as f32,
        );
        let estimate = self.last_segment.unwrap_or(FIRST_SEGMENT_GUESS).max(TICK);
        let t0 = Instant::now();
        let Self {
            session,
            in_name,
            out_name,
            ..
        } = self;
        let result = std::thread::scope(|s| {
            let (tx, rx) = mpsc::channel();
            let opts = &opts;
            s.spawn(move || {
                let run = || -> Result<Vec<f32>, StemError> {
                    let tensor = Tensor::from_array(([1usize, channels, HTDEMUCS_SEGMENT], input))
                        .map_err(model_err)?;
                    let outs = session
                        .run_with_options(ort::inputs![in_name.as_str() => tensor], opts)
                        .map_err(model_err)?;
                    let (shape, data) = outs[out_name.as_str()]
                        .try_extract_tensor::<f32>()
                        .map_err(model_err)?;
                    let want = [1, sources as i64, channels as i64, HTDEMUCS_SEGMENT as i64];
                    if shape[..] != want {
                        return Err(StemError::Model(format!(
                            "output shape {:?}, expected {want:?}",
                            &shape[..]
                        )));
                    }
                    Ok(data.to_vec())
                };
                // A panic inside ort becomes an error, so `scope` does not re-raise it.
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(run))
                    .unwrap_or_else(|_| Err(StemError::Model("the model runtime crashed".into())));
                let _ = tx.send(r);
            });
            let mut last_report = Instant::now();
            loop {
                match rx.recv_timeout(CANCEL_POLL) {
                    Ok(r) => return r,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        if cancel.load(Ordering::Relaxed) {
                            let _ = opts.terminate();
                        }
                        if last_report.elapsed() < TICK {
                            continue;
                        }
                        last_report = Instant::now();
                        let done = (t0.elapsed().as_secs_f32() / estimate.as_secs_f32()).min(0.95);
                        progress(lo + (hi - lo) * done);
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => {
                        return Err(StemError::Model("inference thread ended".into()));
                    }
                }
            }
        });
        self.last_segment = Some(t0.elapsed());
        if cancel.load(Ordering::Relaxed) {
            return Err(StemError::Cancelled);
        }
        result
    }
}

impl StemSeparator for OnnxSeparator {
    fn model_id(&self) -> &str {
        self.info.id
    }
    fn stem_names(&self) -> Vec<StemName> {
        self.info.stem_names()
    }
    /// Mono input is fed as two equal channels and each stem mixed back to mono; more than two
    /// channels is an error. A rate other than [`MODEL_RATE`] is resampled to it and each stem
    /// back to the source rate and frame count.
    fn separate(
        &mut self,
        pcm: &Pcm,
        progress: &dyn Fn(f32),
        cancel: &AtomicBool,
    ) -> Result<Stems, StemError> {
        if !pcm.is_complete() {
            return Err(StemError::Model("input not fully decoded".into()));
        }
        let ch = pcm.channels();
        let input = pcm.to_interleaved();
        let stereo = match ch {
            2 => input,
            // Consumes the mono copy: it is freed once the stereo buffer exists.
            1 => input.into_iter().flat_map(|x| [x, x]).collect(),
            n => {
                return Err(StemError::Model(format!(
                    "{n}-channel audio: only mono and stereo can be split"
                )));
            }
        };
        let rate = pcm.sample_rate();
        let frames = stereo.len() / 2;
        // Progress: with resampling, 0..5 % converts in, 5..95 % is the model, 95..100 % converts
        // the stems back; without it the model owns the whole range.
        let resampling = rate != MODEL_RATE;
        let (lo, span) = if resampling { (0.05, 0.9) } else { (0.0, 1.0) };
        let model_progress = |p: f32| progress(lo + span * p);
        let stereo = to_model_rate(stereo, rate, &mut |f| {
            progress(0.05 * f);
            !cancel.load(Ordering::Relaxed)
        })
        .ok_or(StemError::Cancelled)?;
        let names = self.info.stem_names();
        let out = separate_chunked(
            &stereo,
            2,
            names.len(),
            HTDEMUCS_SEGMENT,
            DEFAULT_OVERLAP,
            &model_progress,
            cancel,
            &mut |seg, buf| self.infer(seg, buf, &model_progress, cancel),
        )?;
        drop(stereo);
        let n_stems = names.len();
        // One stem at a time: each model-rate buffer is freed once its source-rate copy exists.
        let mut stems = Vec::with_capacity(names.len());
        for (si, (name, mut samples)) in names.into_iter().zip(out).enumerate() {
            if cancel.load(Ordering::Relaxed) {
                return Err(StemError::Cancelled);
            }
            if ch == 1 {
                samples = samples
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|[l, r]| 0.5 * (l + r))
                    .collect();
            }
            let samples = from_model_rate(samples, ch, rate, frames, &mut |f| {
                if resampling {
                    progress(0.95 + 0.05 * (si as f32 + f) / n_stems as f32);
                }
                !cancel.load(Ordering::Relaxed)
            })
            .ok_or(StemError::Cancelled)?;
            stems.push(Stem {
                name,
                pcm: StemAudio {
                    sample_rate: rate,
                    channels: ch,
                    samples,
                },
            });
        }
        progress(1.0);
        Stems::new(stems)
    }
}

/// Interleaved stereo at `rate` to [`MODEL_RATE`] (a no-op move when equal). `tick(fraction)`
/// runs about every quarter second of audio and returns `false` to cancel (then `None`).
fn to_model_rate(
    stereo: Vec<f32>,
    rate: u32,
    tick: &mut dyn FnMut(f32) -> bool,
) -> Option<Vec<f32>> {
    if rate == MODEL_RATE {
        return Some(stereo);
    }
    resample_chunked(
        &stereo,
        2,
        rate,
        MODEL_RATE,
        MODEL_RATE as usize / 4,
        &mut |d, t| tick(d as f32 / t as f32),
    )
}

/// Interleaved `channels` audio at [`MODEL_RATE`] back to `rate`, exactly `frames` frames
/// (zero-padded or trimmed at the end).
fn from_model_rate(
    x: Vec<f32>,
    channels: u16,
    rate: u32,
    frames: usize,
    tick: &mut dyn FnMut(f32) -> bool,
) -> Option<Vec<f32>> {
    let mut y = if rate == MODEL_RATE {
        x
    } else {
        resample_chunked(
            &x,
            usize::from(channels),
            MODEL_RATE,
            rate,
            rate as usize / 4,
            &mut |d, t| tick(d as f32 / t as f32),
        )?
    };
    y.resize(frames * usize::from(channels), 0.0);
    Some(y)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)] // Tests panic on purpose.
mod tests {
    use super::*;

    #[test]
    fn rate_round_trip_keeps_tone_and_frame_count() {
        let rate = 48_000;
        let n = rate as usize; // 1 s
        let mut st = Vec::with_capacity(2 * n);
        for i in 0..n {
            let v = 0.5 * (std::f32::consts::TAU * 1000.0 * i as f32 / rate as f32).sin();
            st.extend([v, v]);
        }
        let orig = st.clone();
        let m = to_model_rate(st, rate, &mut |_| true).unwrap();
        assert_eq!(m.len() / 2, 44_100);
        let back = from_model_rate(m, 2, rate, n, &mut |_| true).unwrap();
        assert_eq!(back.len(), orig.len());
        let (lo, hi) = (4_000 * 2, (n - 4_000) * 2);
        let (mut err, mut pow) = (0f64, 0f64);
        for i in lo..hi {
            err += f64::from(back[i] - orig[i]).powi(2);
            pow += f64::from(orig[i]).powi(2);
        }
        let db = 10.0 * (err / pow).log10();
        assert!(db < -60.0, "round-trip error {db:.1} dB");
    }

    #[test]
    fn mono_rate_round_trip_keeps_tone_channels_and_frames() {
        let rate = 48_000;
        let n = rate as usize;
        let mono: Vec<f32> = (0..n)
            .map(|i| 0.5 * (std::f32::consts::TAU * 1000.0 * i as f32 / rate as f32).sin())
            .collect();
        let stereo: Vec<f32> = mono.iter().flat_map(|&x| [x, x]).collect();
        let m = to_model_rate(stereo, rate, &mut |_| true).unwrap();
        let m: Vec<f32> = m
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[l, r]| 0.5 * (l + r))
            .collect();
        let back = from_model_rate(m, 1, rate, n, &mut |_| true).unwrap();
        assert_eq!(back.len(), n);
        let (mut err, mut pow) = (0f64, 0f64);
        for i in 4_000..n - 4_000 {
            err += f64::from(back[i] - mono[i]).powi(2);
            pow += f64::from(mono[i]).powi(2);
        }
        assert!(10.0 * (err / pow).log10() < -60.0);
    }

    #[test]
    fn from_model_rate_pads_and_trims_to_frames() {
        let x = vec![1.0f32; 44_100 * 2];
        assert_eq!(
            from_model_rate(x.clone(), 2, 48_000, 48_001, &mut |_| true)
                .unwrap()
                .len(),
            96_002
        );
        assert_eq!(
            from_model_rate(x, 2, 48_000, 47_990, &mut |_| true)
                .unwrap()
                .len(),
            95_980
        );
    }
}
