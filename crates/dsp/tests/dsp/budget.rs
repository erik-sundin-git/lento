// SPDX-License-Identifier: GPL-3.0-or-later
//! Real-time budget of switches (review M1-06 round 2 #1) and history capacity (#5).
//!
//! Engine work is counted deterministically, not timed: every frame a stretcher consumes
//! in `process` or delivers in `retrieve` counts one. Priming an incoming engine must not
//! push any `process` call above about twice the steady-state work per call.

use crate::chain_util;

use chain_util::{VecSource, cfg};
use lento_dsp::chain::{Chain, Source};
use lento_dsp::stretch::{
    Latency, RubberBand, RubberBandEngine, StretchConfig, StretchError, Stretcher, warm_up,
};
use lento_testkit::signal::stereo_pattern;
use lento_types::{Pitch, Speed};
use std::cell::Cell;

thread_local! {
    static WORK: Cell<usize> = const { Cell::new(0) };
}

/// A stretcher that counts its engine frames into the thread's `WORK`.
struct Counted(RubberBand);

impl Stretcher for Counted {
    fn config(&self) -> StretchConfig {
        self.0.config()
    }
    fn configure(&mut self, cfg: StretchConfig) -> Result<(), StretchError> {
        self.0.configure(cfg)
    }
    fn live_changes_rt_safe(&self) -> bool {
        self.0.live_changes_rt_safe()
    }
    fn set_speed(&mut self, speed: f64) -> f64 {
        self.0.set_speed(speed)
    }
    fn set_pitch_cents(&mut self, cents: f64) -> f64 {
        self.0.set_pitch_cents(cents)
    }
    fn speed(&self) -> f64 {
        self.0.speed()
    }
    fn pitch_cents(&self) -> f64 {
        self.0.pitch_cents()
    }
    fn latency(&self) -> Latency {
        self.0.latency()
    }
    fn samples_required(&self) -> usize {
        self.0.samples_required()
    }
    fn process(&mut self, input: &[&[f32]], last: bool) -> usize {
        let n = self.0.process(input, last);
        WORK.with(|w| w.set(w.get() + n));
        n
    }
    fn available(&self) -> Option<usize> {
        self.0.available()
    }
    fn retrieve(&mut self, output: &mut [&mut [f32]]) -> usize {
        let n = self.0.retrieve(output);
        WORK.with(|w| w.set(w.get() + n));
        n
    }
    fn reset(&mut self) {
        self.0.reset();
    }
}

fn instance(cfg: StretchConfig, engine: RubberBandEngine, speed: f64) -> RubberBand {
    let mut s = RubberBand::new(cfg, engine).expect("instance");
    s.set_speed(speed);
    warm_up(&mut s);
    s
}

/// Run `secs` of output in 512-frame calls; `at(chain, second)` before each call. Returns
/// the engine work of each call.
fn work_per_call<Src: Source, S: Stretcher>(
    chain: &mut Chain<Src, S>,
    sr: u32,
    secs: f64,
    mut at: impl FnMut(&mut Chain<Src, S>, f64),
) -> Vec<usize> {
    let mut buf = vec![0.0f32; 2 * 512];
    let calls = (secs * f64::from(sr) / 512.0) as usize;
    (0..calls)
        .map(|i| {
            at(chain, (i * 512) as f64 / f64::from(sr));
            WORK.with(|w| w.set(0));
            chain.process(&mut buf);
            WORK.with(Cell::get)
        })
        .collect()
}

/// Review round 2 #1: at 20%, 100% and 200%, bypass on, bypass off and a quality swap
/// never make a `process` call do more than 2× the steady-state engine work per call.
#[test]
fn switches_stay_within_twice_the_steady_work() {
    for speed in [0.2, 1.0, 2.0] {
        let input = stereo_pattern(cfg().sample_rate, 7.0 * speed + 2.0);
        let s = Counted(instance(cfg(), RubberBandEngine::R3Finer, 1.0));
        let mut chain = Chain::new(VecSource::new(input), s);
        chain.set_speed(Speed::from_ratio(speed).value);
        chain.set_pitch(Pitch::from_cents(100).value);
        let mut spare = Some(Counted(instance(cfg(), RubberBandEngine::R3Short, 1.0)));
        let work = work_per_call(&mut chain, cfg().sample_rate, 7.0, |c, t| {
            c.set_bypass((2.0..3.5).contains(&t));
            if t >= 5.0
                && let Some(s) = spare.take()
            {
                assert!(c.swap_stretcher(s).is_ok());
            }
        });
        assert!(
            chain.take_retired().is_some(),
            "{speed}: the swap completed"
        );
        let per_s = cfg().sample_rate as usize / 512;
        let steady = *work[per_s / 2..2 * per_s].iter().max().expect("calls");
        let worst = *work[2 * per_s..].iter().max().expect("calls");
        eprintln!(
            "speed {speed}: steady max {steady} frames/call, worst through switches {worst} ({:.2}x)",
            worst as f64 / steady as f64
        );
        assert!(
            worst as f64 <= 2.0 * steady as f64,
            "{speed}: {worst} > 2 × {steady}"
        );
    }
}

/// Review round 2 #5: at 192 kHz and 20% speed, swaps and bypass (following and re-primed
/// engines) stay inside the history; `History::get` debug-asserts every read. The timeline
/// is compressed (1 s steady, 1 s bypass, swap at 2.5 s, 4 s in all): what the history must
/// hold depends on the engines' latency, not on how long each phase lasts.
#[test]
fn history_suffices_at_192_khz() {
    let cfg = StretchConfig {
        sample_rate: 192_000,
        ..cfg()
    };
    for engine in [RubberBandEngine::R3Finer, RubberBandEngine::R2Mixed] {
        let input = stereo_pattern(cfg.sample_rate, 3.0);
        let mut chain = Chain::new(VecSource::new(input), instance(cfg, engine, 0.2));
        chain.set_speed(Speed::from_ratio(0.2).value);
        let mut spare = Some(instance(cfg, engine, 0.2));
        let work = work_per_call(&mut chain, cfg.sample_rate, 4.0, |c, t| {
            c.set_bypass((1.0..2.0).contains(&t));
            if t >= 2.5
                && let Some(s) = spare.take()
            {
                assert!(c.swap_stretcher(s).is_ok());
            }
        });
        assert!(!chain.plays_dry(), "{engine:?}: left bypass");
        assert!(
            chain.take_retired().is_some(),
            "{engine:?}: the swap completed"
        );
        assert_eq!(work.len(), (4.0 * 192_000.0 / 512.0) as usize);
    }
}
