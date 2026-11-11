// SPDX-License-Identifier: GPL-3.0-or-later
//! Shared helpers for the chain tests: an in-memory source, a pass-through mock
//! stretcher, warmed Rubber Band instances and a block-wise render loop.
#![allow(dead_code)]

use slowdown_dsp::stretch::{
    Latency, ProcessMode, RubberBand, RubberBandEngine, StretchConfig, StretchError, Stretcher,
    warm_up,
};
use slowdown_dsp::{Chain, SeekSource, Source, SourceRead};
use slowdown_testkit::signal::{interleave, sine};
use std::collections::VecDeque;

pub const SR: u32 = 48_000;
pub const BLOCK: usize = 512;

pub fn cfg() -> StretchConfig {
    StretchConfig {
        sample_rate: SR,
        channels: 2,
        max_block: BLOCK,
        mode: ProcessMode::RealTime,
    }
}

/// Interleaved stereo source over a buffer; reports `NotReady` for the reads listed in
/// `stalls` (by read index).
pub struct VecSource {
    pub data: Vec<f32>,
    pub pos: usize,
    pub reads: usize,
    pub stalls: Vec<usize>,
}

impl VecSource {
    pub fn new(data: Vec<f32>) -> Self {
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

impl SeekSource for VecSource {
    fn seek(&mut self, frame: u64) {
        self.pos = (frame as usize * 2).min(self.data.len());
    }
}

/// A stretcher that passes audio through unchanged with a 100-frame pad and delay, and
/// counts calls into it. `live` sets `live_changes_rt_safe`; `stuck` makes it report
/// output it never delivers.
pub struct Fifo {
    pub cfg: StretchConfig,
    pub q: [VecDeque<f32>; 2],
    pub live: bool,
    pub stuck: bool,
    pub speed: f64,
    pub cents: f64,
    pub speed_calls: usize,
    pub pitch_calls: usize,
    pub resets: usize,
    pub done: bool,
}

impl Fifo {
    pub fn new(live: bool) -> Self {
        Self {
            cfg: cfg(),
            q: [
                VecDeque::with_capacity(1 << 16),
                VecDeque::with_capacity(1 << 16),
            ],
            live,
            stuck: false,
            speed: 1.0,
            cents: 0.0,
            speed_calls: 0,
            pitch_calls: 0,
            resets: 0,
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
        self.pitch_calls += 1;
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
        if self.stuck {
            return Some(10);
        }
        let n = self.q[0].len();
        if self.done && n == 0 { None } else { Some(n) }
    }
    fn retrieve(&mut self, output: &mut [&mut [f32]]) -> usize {
        if self.stuck {
            return 0;
        }
        let n = output[0].len().min(self.q[0].len());
        for (q, o) in self.q.iter_mut().zip(output.iter_mut()) {
            for (d, s) in o[..n].iter_mut().zip(q.drain(..n)) {
                *d = s;
            }
        }
        n
    }
    fn reset(&mut self) {
        self.resets += 1;
    }
}

/// A real-time Rubber Band instance, warmed up.
pub fn warmed(engine: RubberBandEngine) -> RubberBand {
    let mut s = RubberBand::new(cfg(), engine).expect("instance");
    warm_up(&mut s);
    s
}

/// Run the chain in blocks of `block` frames, appending to `out` until it holds `until`
/// frames or the stream ends. `each(chain, frame)` runs before each block. Returns
/// whether the stream ended.
pub fn run_to<Src: Source, S: Stretcher>(
    chain: &mut Chain<Src, S>,
    out: &mut Vec<f32>,
    block: usize,
    until: usize,
    mut each: impl FnMut(&mut Chain<Src, S>, usize),
) -> bool {
    let mut buf = vec![0.0f32; block * 2];
    while out.len() / 2 < until {
        each(chain, out.len() / 2);
        let n = block.min(until - out.len() / 2);
        let r = chain.process(&mut buf[..n * 2]);
        out.extend_from_slice(&buf[..r.frames * 2]);
        if r.ended {
            return true;
        }
    }
    false
}

/// Run the chain to the end (or exactly `max` frames) in blocks of `block` frames.
pub fn render<Src: Source, S: Stretcher>(
    chain: &mut Chain<Src, S>,
    block: usize,
    max: usize,
    each: impl FnMut(&mut Chain<Src, S>, usize),
) -> Vec<f32> {
    let mut out = Vec::new();
    run_to(chain, &mut out, block, max, each);
    out
}

/// A 440 Hz sine at amplitude 0.5 on both channels, interleaved.
pub fn tone(secs: f64) -> Vec<f32> {
    let x = sine(SR, secs, 440.0, 0.5);
    interleave(&[&x, &x])
}
