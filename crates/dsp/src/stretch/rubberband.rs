// SPDX-License-Identifier: GPL-3.0-or-later
//! Safe wrapper over the Rubber Band C API and the three [`Stretcher`] adapters (ADR 0001).

use super::{
    Latency, MAX_CHANNELS, MAX_PITCH_CENTS, ProcessMode, SPEED_RANGE, StretchConfig, StretchError,
    Stretcher, ffi,
};
use lento_types::{Quality, StretchEngineKind};
use std::ptr::NonNull;

/// Which Rubber Band engine an instance uses. Fixed at construction (SPEC-PLAY-040).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RubberBandEngine {
    /// R3 "finer", standard window: best quality, the default for playback and export.
    R3Finer,
    /// R3 with the short window: lower CPU and latency, for slider drags and weak machines.
    R3Short,
    /// R2 "faster" with transients `Mixed` (the default `Crisp` fails the pitch test).
    /// Speed changes allocate on R2, so [`Stretcher::live_changes_rt_safe`] is `false`.
    R2Mixed,
}

impl RubberBandEngine {
    /// The engine for a user-facing quality mode. The policy itself lives in
    /// [`Quality::engine`]; this only translates the shared kind.
    pub fn for_quality(quality: Quality) -> Self {
        quality.engine().into()
    }
}

/// The one-to-one mapping from the shared engine kind (`lento-types`), the only place
/// the two enums meet.
impl From<StretchEngineKind> for RubberBandEngine {
    fn from(kind: StretchEngineKind) -> Self {
        match kind {
            StretchEngineKind::R3Finer => Self::R3Finer,
            StretchEngineKind::R3Short => Self::R3Short,
            StretchEngineKind::R2Mixed => Self::R2Mixed,
        }
    }
}

/// A Rubber Band instance implementing [`Stretcher`].
#[derive(Debug)]
pub struct RubberBand {
    state: NonNull<ffi::RubberBandState_>,
    cfg: StretchConfig,
    engine: RubberBandEngine,
    /// Applied speed and pitch, kept so a rebuild can restore them.
    speed: f64,
    pitch_cents: f64,
    /// Formant preservation (`SPEC-PLAY-030` AC6), restored on a rebuild too.
    formant: bool,
    /// Set once the final chunk was sent; further `process` calls are no-ops until `reset`
    /// (the engine would drop the input and print to stderr, which is not real-time safe).
    finished: bool,
    /// Offline only: `study` has begun, so speed and pitch are fixed until `reset` (the
    /// engine refuses changes and prints to stderr).
    studied: bool,
    /// Speed/pitch FFI setter calls, for tests.
    #[cfg(test)]
    param_calls: usize,
}

// SAFETY: the state is an owned heap object with no thread affinity (we use
// `OptionThreadingNever`, so it starts no threads), so moving it to another thread is sound.
// It is not `Sync`: every method that touches it takes `&mut self` or is a read on `&self`
// that callers cannot race, because `RubberBand` is not shared across threads.
unsafe impl Send for RubberBand {}

impl RubberBand {
    /// Build an instance at speed 1.0 and no pitch shift. Allocates heavily; never call on a
    /// real-time thread. Call [`super::warm_up`] before using it in real time.
    pub fn new(cfg: StretchConfig, engine: RubberBandEngine) -> Result<Self, StretchError> {
        let state = create(&cfg, engine, 1.0, 0.0)?;
        Ok(Self {
            state,
            cfg,
            engine,
            speed: 1.0,
            pitch_cents: 0.0,
            formant: false,
            finished: false,
            studied: false,
            #[cfg(test)]
            param_calls: 0,
        })
    }

    /// The engine this instance was built with.
    pub fn engine(&self) -> RubberBandEngine {
        self.engine
    }

    fn raw(&self) -> ffi::RubberBandState {
        self.state.as_ptr()
    }
}

fn pitch_scale(cents: f64) -> f64 {
    (cents / 1200.0).exp2()
}

fn create(
    cfg: &StretchConfig,
    engine: RubberBandEngine,
    speed: f64,
    pitch_cents: f64,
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
    // SAFETY: plain constructor taking values only (ratio and scale are finite and positive,
    // since `speed` and `pitch_cents` were clamped); it returns an owned handle or null.
    let raw = unsafe {
        ffi::rubberband_new(
            cfg.sample_rate,
            cfg.channels as u32,
            opts as i32,
            1.0 / speed,
            pitch_scale(pitch_cents),
        )
    };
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

impl Stretcher for RubberBand {
    fn config(&self) -> StretchConfig {
        self.cfg
    }

    fn configure(&mut self, cfg: StretchConfig) -> Result<(), StretchError> {
        // Engine, window, channel count and rate are fixed at construction: rebuild with the
        // current speed and pitch.
        let state = create(&cfg, self.engine, self.speed, self.pitch_cents)?;
        let old = std::mem::replace(&mut self.state, state);
        // SAFETY: `old` was owned by `self` and is no longer reachable from it.
        unsafe { ffi::rubberband_delete(old.as_ptr()) };
        if self.formant {
            self.formant = false;
            self.set_formant_preserved(true);
        }
        self.cfg = cfg;
        self.finished = false;
        self.studied = false;
        Ok(())
    }

    fn live_changes_rt_safe(&self) -> bool {
        self.engine != RubberBandEngine::R2Mixed
    }

    fn set_speed(&mut self, speed: f64) -> f64 {
        // Skip unchanged values (the chain re-sends them) and any change once studied.
        if !speed.is_finite() {
            return self.speed;
        }
        let speed = speed.clamp(SPEED_RANGE.0, SPEED_RANGE.1);
        if speed == self.speed || self.studied {
            return self.speed;
        }
        self.speed = speed;
        #[cfg(test)]
        {
            self.param_calls += 1;
        }
        // SAFETY: valid handle; the ratio is finite and positive.
        unsafe { ffi::rubberband_set_time_ratio(self.raw(), 1.0 / self.speed) };
        self.speed
    }

    fn set_pitch_cents(&mut self, cents: f64) -> f64 {
        if !cents.is_finite() {
            return self.pitch_cents;
        }
        let cents = cents.clamp(-MAX_PITCH_CENTS, MAX_PITCH_CENTS);
        if cents == self.pitch_cents || self.studied {
            return self.pitch_cents;
        }
        self.pitch_cents = cents;
        #[cfg(test)]
        {
            self.param_calls += 1;
        }
        // SAFETY: valid handle; the scale is finite and positive.
        unsafe { ffi::rubberband_set_pitch_scale(self.raw(), pitch_scale(self.pitch_cents)) };
        self.pitch_cents
    }

    fn set_formant_preserved(&mut self, on: bool) -> bool {
        if on != self.formant {
            self.formant = on;
            let opt = if on {
                ffi::RubberBandOptionFormantPreserved
            } else {
                ffi::RubberBandOptionFormantShifted
            };
            // SAFETY: valid handle; it only sets an option flag (no allocation: covered by
            // the engine's no-allocation test).
            unsafe { ffi::rubberband_set_formant_option(self.raw(), opt as i32) };
        }
        self.formant
    }

    fn formant_preserved(&self) -> bool {
        self.formant
    }

    fn speed(&self) -> f64 {
        self.speed
    }

    fn pitch_cents(&self) -> f64 {
        self.pitch_cents
    }

    fn onset_bias(&self) -> f64 {
        let table = match self.engine {
            RubberBandEngine::R3Finer => super::onset::R3_FINER,
            RubberBandEngine::R3Short => super::onset::R3_SHORT,
            RubberBandEngine::R2Mixed => &[], // internal only, not calibrated
        };
        super::onset_bias(table, self.speed, self.pitch_cents)
    }

    fn latency(&self) -> Latency {
        // SAFETY: valid handle; both are plain getters.
        unsafe {
            Latency {
                start_pad: ffi::rubberband_get_preferred_start_pad(self.raw()) as usize,
                start_delay: ffi::rubberband_get_start_delay(self.raw()) as usize,
            }
        }
    }

    fn samples_required(&self) -> usize {
        // SAFETY: valid handle; plain getter.
        unsafe { ffi::rubberband_get_samples_required(self.raw()) as usize }
    }

    fn study(&mut self, input: &[&[f32]], last: bool) {
        let Some((mut ptrs, n)) = in_ptrs(input, self.cfg.channels) else {
            return;
        };
        // Real-time mode ignores study; offline mode fixes the ratios from here on.
        self.studied = self.cfg.mode == ProcessMode::Offline;
        // The C API takes u32 lengths: split longer input instead of truncating it.
        let mut done = 0;
        loop {
            let len = (n - done).min(u32::MAX as usize);
            let final_chunk = done + len >= n;
            // SAFETY: each ptrs[c] points `done` frames into a slice of >= n floats, so
            // `len` floats are readable; study accepts any length.
            unsafe {
                ffi::rubberband_study(
                    self.raw(),
                    ptrs.as_ptr(),
                    len as u32,
                    i32::from(last && final_chunk),
                );
            }
            done += len;
            if final_chunk {
                return;
            }
            for p in &mut ptrs[..self.cfg.channels] {
                // SAFETY: `done < n`, so the pointer stays inside its channel slice.
                *p = unsafe { p.add(len) };
            }
        }
    }

    fn set_expected_input_duration(&mut self, frames: usize) {
        let frames = u32::try_from(frames).unwrap_or(u32::MAX);
        // SAFETY: valid handle; plain setter.
        unsafe { ffi::rubberband_set_expected_input_duration(self.raw(), frames) };
    }

    fn process(&mut self, input: &[&[f32]], last: bool) -> usize {
        if self.finished {
            return 0;
        }
        let Some((ptrs, n)) = in_ptrs(input, self.cfg.channels) else {
            return 0;
        };
        // One engine call per `process`, never more than max_block: feeding more without
        // retrieving in between makes the engine grow its output buffer (allocation).
        let len = n.min(self.cfg.max_block);
        let last = last && len == n;
        if len == 0 && !last {
            return 0;
        }
        // SAFETY: ptrs[..channels] point at >= len readable floats each, and `len` is at
        // most the max process size set at construction.
        unsafe { ffi::rubberband_process(self.raw(), ptrs.as_ptr(), len as u32, i32::from(last)) };
        self.finished = last;
        len
    }

    fn available(&self) -> Option<usize> {
        // SAFETY: valid handle; plain getter (-1 means finished).
        let a = unsafe { ffi::rubberband_available(self.raw()) };
        usize::try_from(a).ok()
    }

    fn retrieve(&mut self, output: &mut [&mut [f32]]) -> usize {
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

    fn reset(&mut self) {
        // SAFETY: valid handle.
        unsafe { ffi::rubberband_reset(self.raw()) };
        self.finished = false;
        self.studied = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chain::{Chain, Source, SourceRead};
    use lento_types::{Pitch, Speed};

    const LEN: usize = 48_000;

    struct Sine(usize);
    impl Source for Sine {
        fn read(&mut self, out: &mut [f32]) -> SourceRead {
            let n = (out.len() / 2).min(LEN - self.0);
            if n == 0 {
                return SourceRead::End;
            }
            for (i, f) in out.as_chunks_mut::<2>().0.iter_mut().take(n).enumerate() {
                let v = (0.06 * (self.0 + i) as f32).sin() * 0.5;
                f.fill(v);
            }
            self.0 += n;
            SourceRead::Frames(n)
        }
    }

    #[test]
    fn studied_offline_render_sends_no_ratio_calls_after_study() {
        let cfg = StretchConfig {
            sample_rate: 48_000,
            channels: 2,
            max_block: 512,
            mode: ProcessMode::Offline,
        };
        let rb = RubberBand::new(cfg, RubberBandEngine::R3Finer).expect("build Rubber Band");
        let mut chain = Chain::new(Sine(0), rb);
        assert_eq!(chain.stretcher().param_calls, 0, "defaults are not re-sent");
        chain.set_speed(Speed::from_percent(70.0).value);
        chain.set_pitch(Pitch::from_cents(200).value);
        chain.set_speed(Speed::from_percent(70.0).value);
        assert_eq!(
            chain.stretcher().param_calls,
            2,
            "unchanged values are skipped"
        );

        let input: Vec<f32> = (0..LEN).map(|i| (0.06 * i as f32).sin() * 0.5).collect();
        let s = chain.stretcher_mut();
        s.set_expected_input_duration(LEN);
        s.study(&[&input, &input], true);
        chain.set_speed(Speed::from_percent(50.0).value);
        let mut out = vec![0.0; 2 * 512];
        let mut frames = 0;
        for _ in 0..1000 {
            let r = chain.process(&mut out);
            frames += r.frames;
            if r.ended {
                break;
            }
        }
        assert!(frames > LEN, "render ran: {frames} frames");
        assert_eq!(
            chain.stretcher().param_calls,
            2,
            "no ratio calls after study"
        );
        assert_eq!(
            chain.stretcher().speed(),
            0.7,
            "speed stays fixed once studied"
        );
    }
}
