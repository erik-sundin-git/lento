// SPDX-License-Identifier: GPL-3.0-or-later
//! Spike: a draft `Stretcher` trait and a safe Rubber Band implementation over the C API.

#[allow(
    non_upper_case_globals,
    non_camel_case_types,
    non_snake_case,
    dead_code,
    unsafe_op_in_unsafe_fn
)]
mod ffi {
    include!(concat!(env!("OUT_DIR"), "/bindings.rs"));
}

/// Upper bound on channels, so channel-pointer arrays live on the stack (no allocation).
pub const MAX_CHANNELS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    /// R2, `OptionEngineFaster`.
    Faster,
    /// R2 with `OptionTransientsMixed` (default is Crisp).
    FasterMixed,
    /// R3, `OptionEngineFiner`, standard window.
    Finer,
    /// R3 with `OptionWindowShort` (lower latency).
    FinerShort,
}

impl Engine {
    pub fn label(self) -> &'static str {
        match self {
            Engine::Faster => "R2 crisp",
            Engine::FasterMixed => "R2 mixed",
            Engine::Finer => "R3 finer",
            Engine::FinerShort => "R3 short",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct StretchConfig {
    pub sample_rate: u32,
    pub channels: usize,
    /// Largest block passed to `process()`; pre-allocated by the engine.
    pub max_block: usize,
    pub engine: Engine,
    /// Real-time (streaming) mode. `false` = offline/studied mode.
    pub realtime: bool,
}

/// Alignment info. Feed `start_pad` zero frames first, then drop `start_delay` output frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Latency {
    pub start_pad: usize,
    pub start_delay: usize,
}

/// Draft engine-agnostic interface (pull model). All methods except `configure` are meant
/// to be called from the DSP thread only.
pub trait Stretcher {
    /// (Re)build for a new format/engine. Allocates; never call on the RT thread.
    fn configure(&mut self, cfg: StretchConfig);
    /// output duration / input duration.
    fn set_time_ratio(&mut self, ratio: f64);
    /// Playback speed (1.0 = original). `ratio = 1 / speed`.
    fn set_speed(&mut self, speed: f64) {
        self.set_time_ratio(1.0 / speed);
    }
    /// Frequency multiplier, `2^(semitones/12)`.
    fn set_pitch_scale(&mut self, scale: f64);
    fn latency(&self) -> Latency;
    /// Input frames needed before more output can appear.
    fn samples_required(&self) -> usize;
    /// Push non-interleaved input; every channel slice has the same length <= max_block.
    fn process(&mut self, input: &[&[f32]], last: bool);
    /// Output frames ready. `None` once everything has been retrieved after `last`.
    fn available(&self) -> Option<usize>;
    /// Pull up to `output[0].len()` frames; returns frames written.
    fn retrieve(&mut self, output: &mut [&mut [f32]]) -> usize;
    /// Clear state, keep configuration (for seeks). Re-prime afterwards.
    fn reset(&mut self);
}

/// Rubber Band via `rubberband-c.h`.
#[derive(Debug)]
pub struct RubberBand {
    state: ffi::RubberBandState,
    cfg: StretchConfig,
}

// The state is an owned heap object with no thread affinity; moving it is fine.
// It is not `Sync`: callers must not share it.
unsafe impl Send for RubberBand {}

impl RubberBand {
    pub fn new(cfg: StretchConfig) -> Self {
        let state = Self::create(&cfg);
        Self { state, cfg }
    }

    fn create(cfg: &StretchConfig) -> ffi::RubberBandState {
        assert!(cfg.channels >= 1 && cfg.channels <= MAX_CHANNELS);
        let mut opts = ffi::RubberBandOptionThreadingNever
            | ffi::RubberBandOptionChannelsTogether
            | ffi::RubberBandOptionPitchHighConsistency;
        if cfg.engine == Engine::FasterMixed {
            opts |= ffi::RubberBandOptionTransientsMixed;
        }
        opts |= if cfg.realtime {
            ffi::RubberBandOptionProcessRealTime
        } else {
            ffi::RubberBandOptionProcessOffline
        };
        opts |= match cfg.engine {
            Engine::Faster | Engine::FasterMixed => ffi::RubberBandOptionEngineFaster,
            Engine::Finer => ffi::RubberBandOptionEngineFiner,
            Engine::FinerShort => {
                ffi::RubberBandOptionEngineFiner | ffi::RubberBandOptionWindowShort
            }
        };
        // Spike hack: extra option bits from the environment, e.g. RB_EXTRA_OPTS=0x200.
        if let Some(x) = std::env::var("RB_EXTRA_OPTS")
            .ok()
            .and_then(|v| u32::from_str_radix(v.trim_start_matches("0x"), 16).ok())
        {
            opts |= x;
        }
        // SAFETY: plain constructor; returns an owned handle (null on failure).
        let state = unsafe {
            ffi::rubberband_new(cfg.sample_rate, cfg.channels as u32, opts as i32, 1.0, 1.0)
        };
        assert!(!state.is_null(), "rubberband_new failed");
        // SAFETY: valid handle.
        unsafe { ffi::rubberband_set_max_process_size(state, cfg.max_block as u32) };
        state
    }

    pub fn engine_version(&self) -> i32 {
        // SAFETY: valid handle.
        unsafe { ffi::rubberband_get_engine_version(self.state) }
    }

    /// Legacy `getLatency()`. Not meaningful for R3 alignment; kept for comparison.
    pub fn legacy_latency(&self) -> usize {
        // SAFETY: valid handle.
        unsafe { ffi::rubberband_get_latency(self.state) as usize }
    }

    /// Offline mode only: pass the whole input through here before `process`.
    pub fn study(&mut self, input: &[&[f32]], last: bool) {
        let (ptrs, n) = in_ptrs(input, self.cfg.channels);
        // SAFETY: ptrs[..channels] point at `n` valid floats each.
        unsafe { ffi::rubberband_study(self.state, ptrs.as_ptr(), n as u32, last as i32) };
    }

    pub fn set_expected_input_duration(&mut self, frames: usize) {
        // SAFETY: valid handle.
        unsafe { ffi::rubberband_set_expected_input_duration(self.state, frames as u32) };
    }
}

fn in_ptrs(input: &[&[f32]], channels: usize) -> ([*const f32; MAX_CHANNELS], usize) {
    debug_assert_eq!(input.len(), channels);
    let n = input.iter().map(|c| c.len()).min().unwrap_or(0);
    let mut ptrs = [std::ptr::null(); MAX_CHANNELS];
    for (p, c) in ptrs.iter_mut().zip(input) {
        *p = c.as_ptr();
    }
    (ptrs, n)
}

impl Drop for RubberBand {
    fn drop(&mut self) {
        // SAFETY: we own the handle and drop it once.
        unsafe { ffi::rubberband_delete(self.state) };
    }
}

impl Stretcher for RubberBand {
    fn configure(&mut self, cfg: StretchConfig) {
        // Engine, window, channel count and rate are fixed at construction: rebuild.
        // SAFETY: we own the old handle.
        unsafe { ffi::rubberband_delete(self.state) };
        self.state = Self::create(&cfg);
        self.cfg = cfg;
    }

    fn set_time_ratio(&mut self, ratio: f64) {
        // SAFETY: valid handle.
        unsafe { ffi::rubberband_set_time_ratio(self.state, ratio) };
    }

    fn set_pitch_scale(&mut self, scale: f64) {
        // SAFETY: valid handle.
        unsafe { ffi::rubberband_set_pitch_scale(self.state, scale) };
    }

    fn latency(&self) -> Latency {
        // SAFETY: valid handle.
        unsafe {
            Latency {
                start_pad: ffi::rubberband_get_preferred_start_pad(self.state) as usize,
                start_delay: ffi::rubberband_get_start_delay(self.state) as usize,
            }
        }
    }

    fn samples_required(&self) -> usize {
        // SAFETY: valid handle.
        unsafe { ffi::rubberband_get_samples_required(self.state) as usize }
    }

    fn process(&mut self, input: &[&[f32]], last: bool) {
        let (ptrs, n) = in_ptrs(input, self.cfg.channels);
        let n = n.min(self.cfg.max_block);
        // SAFETY: ptrs[..channels] point at >= n valid floats; n <= max process size.
        unsafe { ffi::rubberband_process(self.state, ptrs.as_ptr(), n as u32, last as i32) };
    }

    fn available(&self) -> Option<usize> {
        // SAFETY: valid handle.
        let a = unsafe { ffi::rubberband_available(self.state) };
        (a >= 0).then_some(a as usize)
    }

    fn retrieve(&mut self, output: &mut [&mut [f32]]) -> usize {
        debug_assert_eq!(output.len(), self.cfg.channels);
        let n = output.iter().map(|c| c.len()).min().unwrap_or(0);
        let mut ptrs = [std::ptr::null_mut(); MAX_CHANNELS];
        for (p, c) in ptrs.iter_mut().zip(output.iter_mut()) {
            *p = c.as_mut_ptr();
        }
        // SAFETY: ptrs[..channels] point at >= n writable floats.
        unsafe { ffi::rubberband_retrieve(self.state, ptrs.as_ptr(), n as u32) as usize }
    }

    fn reset(&mut self) {
        // SAFETY: valid handle.
        unsafe { ffi::rubberband_reset(self.state) };
    }
}
