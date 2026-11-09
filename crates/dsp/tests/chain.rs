// SPDX-License-Identifier: GPL-3.0-or-later
//! `dsp::Chain` (M1-06): block-size independence, ramps, bypass, volume, live-change rules
//! and allocation-free `process`.

use slowdown_dsp::chain::{Chain, Rendered, Source, SourceRead};
use slowdown_dsp::limiter::CLIP_INDICATOR_DB;
use slowdown_dsp::stretch::{
    Latency, ProcessMode, RubberBand, RubberBandEngine, StretchConfig, StretchError, Stretcher,
    warm_up,
};
use slowdown_testkit::rt::{assert_no_alloc, permit_alloc};
use slowdown_testkit::signal::{channel, interleave, sine, stereo_pattern};
use slowdown_testkit::{assert_no_clicks, null_test};
use slowdown_types::{Pitch, Quality, Speed};
use std::collections::VecDeque;

const SR: u32 = 48_000;
const BLOCK: usize = 512;

fn cfg() -> StretchConfig {
    StretchConfig {
        sample_rate: SR,
        channels: 2,
        max_block: BLOCK,
        mode: ProcessMode::RealTime,
    }
}

/// Interleaved stereo source over a buffer; reports `NotReady` for the reads listed in
/// `stalls` (by read index).
struct VecSource {
    data: Vec<f32>,
    pos: usize,
    reads: usize,
    stalls: Vec<usize>,
}

impl VecSource {
    fn new(data: Vec<f32>) -> Self {
        Self {
            data,
            pos: 0,
            reads: 0,
            stalls: Vec::new(),
        }
    }
}

impl Source for VecSource {
    fn read(&mut self, out: &mut [f32]) -> SourceRead {
        self.reads += 1;
        if self.stalls.contains(&(self.reads - 1)) {
            return SourceRead::NotReady;
        }
        let n = out.len().min(self.data.len() - self.pos);
        if n == 0 {
            return SourceRead::End;
        }
        out[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
        self.pos += n;
        SourceRead::Frames(n / 2)
    }
}

/// A stretcher that passes audio through unchanged with a fixed latency, and records how
/// often its speed was set. `live` sets `live_changes_rt_safe`.
struct Fifo {
    cfg: StretchConfig,
    q: [VecDeque<f32>; 2],
    live: bool,
    speed: f64,
    cents: f64,
    speed_calls: usize,
    done: bool,
}

impl Fifo {
    fn new(live: bool) -> Self {
        Self {
            cfg: cfg(),
            q: [
                VecDeque::with_capacity(1 << 16),
                VecDeque::with_capacity(1 << 16),
            ],
            live,
            speed: 1.0,
            cents: 0.0,
            speed_calls: 0,
            done: false,
        }
    }
}

impl Stretcher for Fifo {
    fn config(&self) -> StretchConfig {
        self.cfg
    }
    fn configure(&mut self, cfg: StretchConfig) -> Result<(), StretchError> {
        self.cfg = cfg;
        Ok(())
    }
    fn live_changes_rt_safe(&self) -> bool {
        self.live
    }
    fn set_speed(&mut self, speed: f64) -> f64 {
        self.speed_calls += 1;
        self.speed = speed;
        speed
    }
    fn set_pitch_cents(&mut self, cents: f64) -> f64 {
        self.cents = cents;
        cents
    }
    fn speed(&self) -> f64 {
        self.speed
    }
    fn pitch_cents(&self) -> f64 {
        self.cents
    }
    fn latency(&self) -> Latency {
        Latency {
            start_pad: 100,
            start_delay: 100,
        }
    }
    fn samples_required(&self) -> usize {
        0
    }
    fn process(&mut self, input: &[&[f32]], last: bool) -> usize {
        for (q, c) in self.q.iter_mut().zip(input) {
            q.extend(c.iter());
        }
        self.done |= last;
        input[0].len()
    }
    fn available(&self) -> Option<usize> {
        let n = self.q[0].len();
        if self.done && n == 0 { None } else { Some(n) }
    }
    fn retrieve(&mut self, output: &mut [&mut [f32]]) -> usize {
        let n = output[0].len().min(self.q[0].len());
        for (q, o) in self.q.iter_mut().zip(output.iter_mut()) {
            for (d, s) in o[..n].iter_mut().zip(q.drain(..n)) {
                *d = s;
            }
        }
        n
    }
    fn reset(&mut self) {}
}

fn warmed(engine: RubberBandEngine) -> RubberBand {
    let mut s = RubberBand::new(cfg(), engine).expect("instance");
    warm_up(&mut s);
    s
}

/// Run the chain to the end (or exactly `max` frames) in blocks of `block` frames, calling
/// `each(chain, frames_so_far)` before each block.
fn render<Src: Source, S: Stretcher>(
    chain: &mut Chain<Src, S>,
    block: usize,
    max: usize,
    mut each: impl FnMut(&mut Chain<Src, S>, usize),
) -> Vec<f32> {
    let mut out = Vec::new();
    let mut buf = vec![0.0f32; block * 2];
    while out.len() / 2 < max {
        each(chain, out.len() / 2);
        let n = block.min(max - out.len() / 2);
        let r: Rendered = chain.process(&mut buf[..n * 2]);
        out.extend_from_slice(&buf[..r.frames * 2]);
        if r.ended {
            break;
        }
    }
    out
}

fn tone(secs: f64) -> Vec<f32> {
    let x = sine(SR, secs, 440.0, 0.5);
    interleave(&[&x, &x])
}

/// The output does not depend on the caller's block size (M1-06, SPEC-EXP-001: live and
/// export run the same chain), through the real engine with speed, pitch and a volume ramp.
#[test]
fn output_is_independent_of_block_size() {
    let input = stereo_pattern(SR, 2.0);
    let run = |block: usize| {
        let mut chain = Chain::new(
            VecSource::new(input.clone()),
            warmed(RubberBandEngine::R3Finer),
        );
        chain.set_speed(Speed::from_percent(70.0).value);
        chain.set_pitch(Pitch::from_cents(300).value);
        // A volume ramp starting at the same frame for every block size.
        let mut out = render(&mut chain, block, 20_000, |_, _| {});
        chain.set_volume_db(-12.0);
        out.extend(render(&mut chain, block, usize::MAX, |_, _| {}));
        out
    };
    let reference = run(BLOCK);
    assert!(reference.len() > 2 * 120_000, "{} samples", reference.len());
    for block in [64, 333, 1000, 4096] {
        let out = run(block);
        assert_eq!(out.len(), reference.len(), "block {block}: length differs");
        let worst = out
            .iter()
            .zip(&reference)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        assert!(
            worst <= 1e-6,
            "block {block}: max difference {worst} (> -120 dB)"
        );
    }
}

/// SPEC-PLAY-050 AC1/AC2, SPEC-DSP-002: volume steps between 0 dB, −40 dB and mute every
/// 30 ms glide without clicks; mute is silent and 0 dB is exact.
#[test]
fn volume_sweeps_do_not_click_and_reach_their_targets() {
    let input = tone(1.0);
    let mut chain = Chain::new(VecSource::new(input.clone()), Fifo::new(true));
    // The last change (at 28 800) is +3 dB, which is clamped to 0 dB.
    let steps = [3.0, -40.0, f32::NEG_INFINITY, -6.0];
    let out = render(&mut chain, 480, usize::MAX, |c, at| {
        if at < 30_000 && at % 1440 == 0 {
            c.set_volume_db(steps[at / 1440 % steps.len()]);
        }
    });
    // Skip the tone's own onset after the limiter delay's silence (testkit follow-up).
    assert_no_clicks(&channel(&out, 2, 0)[1000..], SR);
    assert_eq!(chain.volume_db(), 0.0, "+3 dB is clamped to 0 dB");
    // Once that change has settled, the output equals the input, delayed by the limiter.
    let d = chain.latency_frames();
    for i in 31_000..input.len() / 2 {
        assert_eq!(out[2 * (i + d)], input[2 * i], "frame {i}");
    }
    let mut muted = Chain::new(VecSource::new(input), Fifo::new(true));
    muted.set_volume_db(f32::NEG_INFINITY);
    let out = render(&mut muted, 512, 10_000, |_, _| {});
    assert!(out[2 * 2000..].iter().all(|&x| x == 0.0), "mute is silent");
}

/// SPEC-DSP-002, SPEC-PLAY-020 AC3: speed and pitch swept every block through the real
/// engine produce no clicks.
#[test]
fn speed_and_pitch_sweeps_do_not_click() {
    let mut chain = Chain::new(VecSource::new(tone(3.0)), warmed(RubberBandEngine::R3Short));
    let out = render(&mut chain, 256, usize::MAX, |c, at| {
        let t = at as f64 / f64::from(SR);
        let pct = 100.0 - 50.0 * (t * 1.5).sin().abs();
        c.set_speed(Speed::from_percent(pct).value);
        c.set_pitch(Pitch::from_cents((200.0 * (t * 2.0).sin()) as i32).value);
    });
    // Skip the start-up and the abrupt end of the input tone (at 3 s of input, ≥ 3 s out).
    assert_no_clicks(&channel(&out, 2, 0)[4096..3 * SR as usize], SR);
}

/// SPEC-PLAY-041 AC1 / SPEC-PLAY-021 AC1: with bypass on, the output nulls against the
/// input below −90 dBFS whatever speed and pitch are set, and the settings are kept.
#[test]
fn bypass_nulls_against_the_input() {
    let input = stereo_pattern(SR, 2.0);
    let mut chain = Chain::new(
        VecSource::new(input.clone()),
        warmed(RubberBandEngine::R3Finer),
    );
    let (speed, pitch) = (
        Speed::from_percent(50.0).value,
        Pitch::from_cents(-700).value,
    );
    chain.set_speed(speed);
    chain.set_pitch(pitch);
    chain.set_bypass(true);
    let out = render(&mut chain, 512, usize::MAX, |_, _| {});
    let d = chain.latency_frames();
    assert_eq!(out.len(), input.len() + 2 * d);
    for ch in 0..2 {
        let n = null_test(&channel(&input, 2, ch), &channel(&out, 2, ch), 4096).expect("null");
        assert_eq!(n.lag, d as isize, "only the limiter's look-ahead delays it");
        assert!(n.residual_dbfs < -90.0, "ch {ch}: {n:?}");
    }
    assert_eq!((chain.speed(), chain.pitch()), (speed, pitch));
}

/// SPEC-PLAY-041 AC2: toggling bypass mid-stream does not click and changes no stored
/// setting; the stream then continues through the stretcher.
#[test]
fn bypass_toggles_do_not_click() {
    let mut chain = Chain::new(VecSource::new(tone(3.0)), warmed(RubberBandEngine::R3Short));
    let (speed, pitch) = (
        Speed::from_percent(75.0).value,
        Pitch::from_cents(150).value,
    );
    chain.set_speed(speed);
    chain.set_pitch(pitch);
    let out = render(&mut chain, 300, 150_000, |c, at| {
        c.set_bypass((at / 14_000) % 2 == 1);
    });
    assert_no_clicks(&channel(&out, 2, 0)[4096..], SR);
    assert_eq!((chain.speed(), chain.pitch()), (speed, pitch));
    assert!(!chain.bypass());
}

/// When the engine's live changes are not real-time safe, `process` never calls into it:
/// the change is stored and reported, and a swapped-in instance carries it.
#[test]
fn unsafe_live_changes_wait_for_a_swap() {
    let mut chain = Chain::new(VecSource::new(tone(1.0)), Fifo::new(false));
    chain.set_speed(Speed::from_percent(50.0).value);
    let _ = render(&mut chain, 512, 4800, |_, _| {});
    assert_eq!(chain.stretcher_mut().speed_calls, 0);
    assert!(chain.stretch_change_pending());
    let mut next = Fifo::new(false);
    next.set_speed(chain.speed().ratio());
    assert!(chain.swap_stretcher(next).is_ok());
    let _ = render(&mut chain, 512, 4800, |_, _| {});
    assert!(!chain.stretch_change_pending());
    assert!(chain.take_retired().is_some());
}

/// A source underrun yields counted silence, then playback resumes; the end is reported.
#[test]
fn source_underrun_and_end_are_reported() {
    let mut src = VecSource::new(tone(0.5));
    src.stalls = vec![3, 4];
    let mut chain = Chain::new(src, Fifo::new(true));
    let mut buf = vec![0.0f32; 1024];
    let (mut frames, mut starved) = (0, 0);
    loop {
        let r = chain.process(&mut buf);
        frames += r.frames;
        starved += r.starved;
        if r.ended {
            break;
        }
    }
    assert!(starved > 0, "the stalls were not reported");
    assert_eq!(frames, 24_000 + starved + chain.latency_frames());
}

/// SPEC-DSP-030 AC1/AC4/AC5/AC6: the chain (live and export alike) ends in the limiter:
/// a source 12 dB over full scale stays under −1 dBFS with the reduction reported, and
/// with the limiter off it is hard-clamped to ±1.0 (SPEC-DSP-031).
#[test]
fn limiter_is_the_last_stage_of_the_chain() {
    let loud: Vec<f32> = tone(1.0).iter().map(|x| x * 8.0).collect();
    let mut chain = Chain::new(VecSource::new(loud.clone()), Fifo::new(true));
    assert!(chain.limiter(), "on by default");
    let mut buf = vec![0.0f32; 2 * 4800];
    chain.process(&mut buf);
    let peak = |x: &[f32]| x.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(peak(&buf) <= 10f32.powf(-1.0 / 20.0), "peak {}", peak(&buf));
    assert!(chain.gain_reduction_db() > CLIP_INDICATOR_DB);
    let mut chain = Chain::new(VecSource::new(loud), Fifo::new(true));
    chain.set_limiter(false);
    chain.process(&mut buf);
    assert_eq!(peak(&buf), 1.0);
    assert_eq!(chain.gain_reduction_db(), 0.0);
}

/// One place maps quality modes to engines (M1.md follow-up, SPEC-PLAY-040).
#[test]
fn quality_maps_to_engines() {
    assert_eq!(
        RubberBandEngine::for_quality(Quality::Best),
        RubberBandEngine::R3Finer
    );
    assert_eq!(
        RubberBandEngine::for_quality(Quality::Fast),
        RubberBandEngine::R3Short
    );
}

/// CLAUDE.md rule 3, SPEC-DSP-002 AC2: `process` and every parameter call make no heap
/// operation, at the speed and pitch extremes, across bypass toggles and a stretcher swap.
#[test]
fn process_does_not_allocate() {
    for engine in [RubberBandEngine::R3Finer, RubberBandEngine::R3Short] {
        let mut chain = Chain::new(VecSource::new(tone(4.0)), warmed(engine));
        let spare = warmed(engine);
        let mut buf = vec![0.0f32; 2 * 700];
        let extremes = [(20.0, 1250), (200.0, -1250), (20.0, -1250), (200.0, 1250)];
        let mut spare = Some(spare);
        assert_no_alloc(|| {
            for i in 0..200 {
                if i % 25 == 0 {
                    let (pct, cents) = extremes[(i / 25) % extremes.len()];
                    chain.set_speed(Speed::from_percent(pct).value);
                    chain.set_pitch(Pitch::from_cents(cents).value);
                    chain.set_volume_db(-3.0 * (i % 4) as f32);
                }
                if i % 40 == 20 {
                    chain.set_bypass(!chain.bypass());
                }
                if i == 100 {
                    let s = spare.take().expect("spare");
                    assert!(chain.swap_stretcher(s).is_ok());
                }
                chain.process(&mut buf);
            }
        });
        permit_alloc(|| drop(chain.take_retired().expect("swap completed")));
    }
}
