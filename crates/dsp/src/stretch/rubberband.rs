// SPDX-License-Identifier: GPL-3.0-or-later
//! Safe wrapper over the Rubber Band C API (ADR 0001).

use super::{
    Latency, MAX_CHANNELS, MAX_PITCH_CENTS, ProcessMode, SPEED_RANGE, StretchConfig, StretchError,
    ffi,
};
use std::ptr::NonNull;

/// Which Rubber Band engine an instance uses. Fixed at construction (SPEC-PLAY-040).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RubberBandEngine {
    /// R3 "finer", standard window: best quality, the default for playback and export.
    R3Finer,
    /// R3 with the short window: lower CPU and latency, for slider drags and weak machines.
    R3Short,
    /// R2 "faster" with transients `Mixed` (the default `Crisp` fails the pitch test).
    /// Not `rt-critical` for speed changes: `set_speed` allocates on R2.
    R2Mixed,
}

/// A Rubber Band instance.
#[derive(Debug)]
pub struct RubberBand {
    state: NonNull<ffi::RubberBandState_>,
    cfg: StretchConfig,
    engine: RubberBandEngine,
}

// SAFETY: the state is an owned heap object with no thread affinity (we use
// `OptionThreadingNever`, so it starts no threads), so moving it to another thread is sound.
// It is not `Sync`: every method that touches it takes `&mut self` or is a read on `&self`
// that callers cannot race, because `RubberBand` is not shared across threads.
unsafe impl Send for RubberBand {}

impl RubberBand {
    /// Build an instance. Allocates heavily; never call on a real-time thread.
    pub fn new(cfg: StretchConfig, engine: RubberBandEngine) -> Result<Self, StretchError> {
        let state = create(&cfg, engine)?;
        Ok(Self { state, cfg, engine })
    }

    /// The engine this instance was built with.
    pub fn engine(&self) -> RubberBandEngine {
        self.engine
    }

    /// Build a new instance with this one's engine and `cfg`, replacing the old one.
    fn rebuild(&mut self, cfg: StretchConfig) -> Result<(), StretchError> {
        let state = create(&cfg, self.engine)?;
        let old = std::mem::replace(&mut self.state, state);
        // SAFETY: `old` was owned by `self` and is no longer reachable from it.
        unsafe { ffi::rubberband_delete(old.as_ptr()) };
        self.cfg = cfg;
        Ok(())
    }

    fn raw(&self) -> ffi::RubberBandState {
        self.state.as_ptr()
    }
}

fn create(
    cfg: &StretchConfig,
    engine: RubberBandEngine,
) -> Result<NonNull<ffi::RubberBandState_>, StretchError> {
    if !(1..=MAX_CHANNELS).contains(&cfg.channels) {
        return Err(StretchError::InvalidConfig("channels must be 1..=8"));
    }
    if cfg.sample_rate == 0 || cfg.max_block == 0 {
        return Err(StretchError::InvalidConfig(
            "sample rate and max block must be > 0",
        ));
    }
    let max_block = u32::try_from(cfg.max_block)
        .map_err(|_| StretchError::InvalidConfig("max block too large"))?;
    let mut opts = ffi::RubberBandOptionThreadingNever
        | ffi::RubberBandOptionChannelsTogether
        | ffi::RubberBandOptionPitchHighConsistency;
    opts |= match cfg.mode {
        ProcessMode::RealTime => ffi::RubberBandOptionProcessRealTime,
        ProcessMode::Offline => ffi::RubberBandOptionProcessOffline,
    };
    opts |= match engine {
        RubberBandEngine::R3Finer => ffi::RubberBandOptionEngineFiner,
        RubberBandEngine::R3Short => {
            ffi::RubberBandOptionEngineFiner | ffi::RubberBandOptionWindowShort
        }
        RubberBandEngine::R2Mixed => {
            ffi::RubberBandOptionEngineFaster | ffi::RubberBandOptionTransientsMixed
        }
    };
    // SAFETY: plain constructor taking values only; it returns an owned handle or null.
    let raw =
        unsafe { ffi::rubberband_new(cfg.sample_rate, cfg.channels as u32, opts as i32, 1.0, 1.0) };
    let state = NonNull::new(raw).ok_or(StretchError::EngineFailed)?;
    // SAFETY: `state` is a valid handle we own.
    unsafe { ffi::rubberband_set_max_process_size(state.as_ptr(), max_block) };
    Ok(state)
}

/// Channel pointers on the stack, and the common frame count, or `None` for a wrong
/// channel count.
fn in_ptrs(input: &[&[f32]], channels: usize) -> Option<([*const f32; MAX_CHANNELS], usize)> {
    if input.len() != channels {
        return None;
    }
    let mut ptrs = [std::ptr::null(); MAX_CHANNELS];
    for (p, c) in ptrs.iter_mut().zip(input) {
        *p = c.as_ptr();
    }
    Some((ptrs, input.iter().map(|c| c.len()).min().unwrap_or(0)))
}

impl Drop for RubberBand {
    fn drop(&mut self) {
        // SAFETY: we own the handle and drop it exactly once.
        unsafe { ffi::rubberband_delete(self.raw()) };
    }
}

impl RubberBand {
    /// The fixed settings of this instance.
    pub fn config(&self) -> StretchConfig {
        self.cfg
    }

    /// Rebuild for new settings. Allocates; never call on a real-time thread.
    pub fn configure(&mut self, cfg: StretchConfig) -> Result<(), StretchError> {
        // Engine, window, channel count and rate are fixed at construction: rebuild.
        self.rebuild(cfg)
    }

    /// Set playback speed (1.0 = original), clamped to [`SPEED_RANGE`].
    pub fn set_speed(&mut self, speed: f64) {
        if !speed.is_finite() {
            return;
        }
        let ratio = 1.0 / speed.clamp(SPEED_RANGE.0, SPEED_RANGE.1);
        // SAFETY: valid handle; `ratio` is finite and positive.
        unsafe { ffi::rubberband_set_time_ratio(self.raw(), ratio) };
    }

    /// Set the pitch shift in cents, clamped to ±[`MAX_PITCH_CENTS`].
    pub fn set_pitch_cents(&mut self, cents: f64) {
        if !cents.is_finite() {
            return;
        }
        let scale = (cents.clamp(-MAX_PITCH_CENTS, MAX_PITCH_CENTS) / 1200.0).exp2();
        // SAFETY: valid handle; `scale` is finite and positive.
        unsafe { ffi::rubberband_set_pitch_scale(self.raw(), scale) };
    }

    /// Alignment values for real-time mode.
    pub fn latency(&self) -> Latency {
        // SAFETY: valid handle; both are plain getters.
        unsafe {
            Latency {
                start_pad: ffi::rubberband_get_preferred_start_pad(self.raw()) as usize,
                start_delay: ffi::rubberband_get_start_delay(self.raw()) as usize,
            }
        }
    }

    /// Input frames needed before more output can appear.
    pub fn samples_required(&self) -> usize {
        // SAFETY: valid handle; plain getter.
        unsafe { ffi::rubberband_get_samples_required(self.raw()) as usize }
    }

    /// Offline mode: a first pass over the whole input.
    pub fn study(&mut self, input: &[&[f32]], last: bool) {
        let Some((ptrs, n)) = in_ptrs(input, self.cfg.channels) else {
            return;
        };
        let n = u32::try_from(n).unwrap_or(u32::MAX);
        // SAFETY: ptrs[..channels] point at >= n readable floats each; offline study takes
        // any length.
        unsafe { ffi::rubberband_study(self.raw(), ptrs.as_ptr(), n, i32::from(last)) };
    }

    /// Offline mode: the total input length in frames.
    pub fn set_expected_input_duration(&mut self, frames: usize) {
        let frames = u32::try_from(frames).unwrap_or(u32::MAX);
        // SAFETY: valid handle; plain setter.
        unsafe { ffi::rubberband_set_expected_input_duration(self.raw(), frames) };
    }

    /// Push input; `last` marks the end of the stream. Wrong channel counts are ignored.
    pub fn process(&mut self, input: &[&[f32]], last: bool) {
        let Some((mut ptrs, n)) = in_ptrs(input, self.cfg.channels) else {
            return;
        };
        if n == 0 && !last {
            return;
        }
        let step = self.cfg.max_block;
        let mut done = 0;
        loop {
            let len = step.min(n - done);
            let final_chunk = done + len >= n;
            // SAFETY: each ptrs[c] points `done` frames into a slice of >= n floats, so
            // `len` floats are readable; `len <= max_block`, the size set at construction.
            unsafe {
                ffi::rubberband_process(
                    self.raw(),
                    ptrs.as_ptr(),
                    len as u32,
                    i32::from(last && final_chunk),
                );
            }
            done += len;
            if final_chunk {
                break;
            }
            for p in &mut ptrs[..self.cfg.channels] {
                // SAFETY: `done < n`, so the pointer stays inside its channel slice.
                *p = unsafe { p.add(len) };
            }
        }
    }

    /// Output frames ready, or `None` once everything has been retrieved after `last`.
    pub fn available(&self) -> Option<usize> {
        // SAFETY: valid handle; plain getter (-1 means finished).
        let a = unsafe { ffi::rubberband_available(self.raw()) };
        usize::try_from(a).ok()
    }

    /// Pull up to `output[0].len()` frames and return how many were written.
    pub fn retrieve(&mut self, output: &mut [&mut [f32]]) -> usize {
        if output.len() != self.cfg.channels {
            return 0;
        }
        // Never ask for more than is ready: Rubber Band then prints a warning to stderr,
        // which is a syscall on the real-time thread.
        let n = output.iter().map(|c| c.len()).min().unwrap_or(0);
        let n = n.min(self.available().unwrap_or(0));
        if n == 0 {
            return 0;
        }
        let n = u32::try_from(n).unwrap_or(u32::MAX);
        let mut ptrs = [std::ptr::null_mut(); MAX_CHANNELS];
        for (p, c) in ptrs.iter_mut().zip(output.iter_mut()) {
            *p = c.as_mut_ptr();
        }
        // SAFETY: ptrs[..channels] point at >= n writable floats each, borrowed mutably.
        unsafe { ffi::rubberband_retrieve(self.raw(), ptrs.as_ptr(), n) as usize }
    }

    /// Clear audio state and keep the settings. Allocates on R3: not for real-time use.
    pub fn reset(&mut self) {
        // SAFETY: valid handle.
        unsafe { ffi::rubberband_reset(self.raw()) };
    }
}
