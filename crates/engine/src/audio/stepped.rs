// SPDX-License-Identifier: GPL-3.0-or-later
//! The live stretcher, with one speed change scheduled at an exact input frame, so the
//! trainer's step lands on the loop wrap (`SPEC-TRAIN-001` AC3) without a stretcher reset.
//!
//! R3 analyses a frame once it holds a whole window (2 × start pad) of input past the
//! frame's start, and a ratio set between two `process` calls applies from the next frame
//! analysed on: the input→output map kinks at that frame's centre, one pad behind the
//! newest input (the `StretchCalculator` checkpoints there). The chain feeds its engine
//! from source frame −pad, so a step heard from read frame W on belongs at input frame
//! W + 2 × pad: [`Stepped::process`] splits the block there. Measured on click tracks
//! (`rt_tests::trainer_steps_*`, click peaks): wrap intervals within ±1.1 ms from 100 %
//! and 150 %, where the old "1.5 × pad" left +2.7 to +13.7 ms. What is left is R3's
//! transient placement: at a given speed it puts click peaks a fixed distance from the
//! ideal (≈ −270 frames at 50 %, −140 at 65 %, −64 at 75 %, 0 at 100 % and 150 %, +18 at
//! 120–130 %, +15 at 200 %, 48 kHz), so a step shifts the first click after the wrap by
//! the difference: ≈ +2.7 ms at 50 → 65 %, under 0.5 ms for the default 5-point steps and
//! for every step at or above 100 %. Every method is `rt-critical` (after the engine's
//! warm-up).

use lento_dsp::stretch::{
    Latency, MAX_CHANNELS, RubberBand, StretchConfig, StretchError, Stretcher,
};

#[derive(Debug)]
pub(crate) struct Stepped {
    inner: RubberBand,
    /// Frames fed so far, and the read frame of the first (`None`: unknown, a spare
    /// swapped in mid-chain).
    fed: u64,
    origin: Option<i64>,
    /// The start pad when the chain began (the chain sets the pitch later).
    pad: i64,
    /// The scheduled change: (input frame, speed ratio).
    at: Option<(u64, f64)>,
    fired: bool,
}

impl Stepped {
    /// `chain_start`: the chain starts with this engine (it primes it at frame 0).
    pub(crate) fn new(inner: RubberBand, chain_start: bool) -> Self {
        let pad = inner.latency().start_pad as i64;
        Self {
            inner,
            fed: 0,
            origin: chain_start.then_some(-pad),
            pad,
            at: None,
            fired: false,
        }
    }

    /// The input frame where a speed change heard from read frame `w` on belongs.
    pub(crate) fn input_frame(&self, w: u64) -> Option<u64> {
        u64::try_from(w as i64 + self.pad - self.origin?).ok()
    }

    /// The start pad the chain began with (frames).
    pub(crate) fn pad(&self) -> u64 {
        self.pad as u64
    }

    pub(crate) fn schedule(&mut self, at: Option<(u64, f64)>) {
        self.at = at;
    }

    /// Whether a change is scheduled and not yet applied.
    #[cfg(test)]
    pub(crate) fn pending(&self) -> bool {
        self.at.is_some()
    }

    /// Whether the scheduled change was applied since the last call.
    pub(crate) fn take_fired(&mut self) -> bool {
        std::mem::take(&mut self.fired)
    }

    fn feed(&mut self, input: &[&[f32]], from: usize, to: usize, last: bool) -> usize {
        if from >= to && !last {
            return 0;
        }
        let mut part: [&[f32]; MAX_CHANNELS] = [&[]; MAX_CHANNELS];
        for (p, c) in part.iter_mut().zip(input) {
            *p = c.get(from..to).unwrap_or_default();
        }
        self.inner
            .process(&part[..input.len().min(MAX_CHANNELS)], last)
    }
}

impl Stretcher for Stepped {
    fn config(&self) -> StretchConfig {
        self.inner.config()
    }
    fn configure(&mut self, cfg: StretchConfig) -> Result<(), StretchError> {
        self.origin = None;
        self.inner.configure(cfg)
    }
    fn live_changes_rt_safe(&self) -> bool {
        self.inner.live_changes_rt_safe()
    }
    fn set_speed(&mut self, speed: f64) -> f64 {
        // The scheduled speed waits for its split: the chain asks for it early when it
        // leaves the dry lane ahead of the wrap (`rt::train`).
        let tenths = |s: f64| (s * 1000.0).round() as i64;
        if self.at.is_some_and(|(_, s)| tenths(s) == tenths(speed)) {
            return self.inner.speed();
        }
        self.inner.set_speed(speed)
    }
    fn set_pitch_cents(&mut self, cents: f64) -> f64 {
        self.inner.set_pitch_cents(cents)
    }
    fn speed(&self) -> f64 {
        self.inner.speed()
    }
    fn pitch_cents(&self) -> f64 {
        self.inner.pitch_cents()
    }
    /// Forwarded: the count-in is placed by the engine's onset bias (M2-05b3).
    fn onset_bias(&self) -> f64 {
        self.inner.onset_bias()
    }
    fn set_formant_preserved(&mut self, on: bool) -> bool {
        self.inner.set_formant_preserved(on)
    }
    fn formant_preserved(&self) -> bool {
        self.inner.formant_preserved()
    }
    fn latency(&self) -> Latency {
        self.inner.latency()
    }
    fn samples_required(&self) -> usize {
        self.inner.samples_required()
    }
    fn process(&mut self, input: &[&[f32]], last: bool) -> usize {
        let n = input.first().map_or(0, |c| c.len());
        let (mut k, mut done) = (0, 0);
        if let Some((at, speed)) = self.at.filter(|a| a.0 < self.fed + n as u64) {
            k = at.saturating_sub(self.fed) as usize;
            done = self.feed(input, 0, k, false);
            self.inner.set_speed(speed);
            (self.at, self.fired) = (None, true);
        }
        self.fed += n as u64;
        done + self.feed(input, k, n, last)
    }
    fn available(&self) -> Option<usize> {
        self.inner.available()
    }
    fn retrieve(&mut self, output: &mut [&mut [f32]]) -> usize {
        self.inner.retrieve(output)
    }
    fn reset(&mut self) {
        self.origin = None;
        self.inner.reset();
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::audio::worker::{Key, build};

    /// The engine gets the new speed at the scheduled input frame: same output as an
    /// engine split there by hand, not as one changed two blocks later.
    #[test]
    fn the_change_lands_on_its_input_frame() {
        let key = Key {
            rate: 48_000,
            channels: 1,
            quality: lento_types::Quality::Best,
        };
        let x = lento_testkit::signal::sine(48_000, 0.5, 440.0, 0.5);
        let mut s = Stepped::new(build(key).unwrap(), true);
        let pad = s.latency().start_pad as u64;
        let at = s.input_frame(700).unwrap();
        assert_eq!(at, 700 + 2 * pad);
        // The chain's pitch is set after it is built: the frame keeps the pad it began with.
        s.set_pitch_cents(500.0);
        assert_eq!(s.input_frame(700), Some(at));
        s.set_pitch_cents(0.0);
        s.schedule(Some((at, 0.75)));
        // The scheduled speed is held back for the split; any other applies at once.
        assert_eq!(s.set_speed(0.75), 1.0);
        assert_eq!(s.speed(), 1.0);
        assert_eq!(s.set_speed(0.9), 0.9);
        s.set_speed(1.0);
        let (mut by_hand, mut late) = (build(key).unwrap(), build(key).unwrap());
        let run = |st: &mut dyn Stretcher, split: u64| {
            let mut out = vec![];
            for (i, b) in x.chunks(512).enumerate() {
                let (from, k) = ((i * 512) as u64, b.len() as u64);
                let cut = split.saturating_sub(from).min(k) as usize;
                for (part, change) in [(&b[..cut], true), (&b[cut..], false)] {
                    if !part.is_empty() {
                        st.process(&[part], false);
                    }
                    if change && (from..from + k).contains(&split) {
                        st.set_speed(0.75);
                    }
                }
                let mut o = vec![0.0; st.available().unwrap_or(0)];
                st.retrieve(&mut [&mut o]);
                out.extend(o);
            }
            out
        };
        let got = run(&mut s, u64::MAX);
        assert!(s.take_fired() && s.speed() == 0.75);
        assert!(got.iter().skip(2 * at as usize).any(|v| v.abs() > 0.1));
        assert_eq!(got, run(&mut by_hand, at));
        assert_ne!(got, run(&mut late, at + 1024));
    }
}
