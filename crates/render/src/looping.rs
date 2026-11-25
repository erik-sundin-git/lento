// SPDX-License-Identifier: GPL-3.0-or-later
//! Loop export (SPEC-EXP-021 AC1/AC2, SPEC-LOOP-010/011/012): N passes of A-B through the
//! same `LoopReader` and `Chain` as live playback, with pre-roll, gap and count-in.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use lento_decode::Pcm;
use lento_dsp::stretch::build_live;
use lento_dsp::{Chain, GapLen, LoopReader, Seam, Source, SourceRead};
use lento_types::LoopRegion;

use crate::driver::{CHUNK, RangeSource, fade, wait_length};
use crate::{Progress, RenderError, Rendered, Settings};

/// A loop render: the engine's `LoopSettings` fields plus the number of passes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoopExport {
    pub region: LoopRegion,
    /// Passes of A-B to render, at least 1 (SPEC-EXP-021 AC1: 1-999).
    pub passes: u32,
    /// Wrap crossfade in ms, 5-20 (`LOOP_XFADE_MS` is the default).
    pub crossfade_ms: f64,
    /// Beat length in song seconds (the grid's `beat_len()`, or `(B - A) / beats_per_loop`);
    /// `None` turns gaps in beats and the count-in off, as live.
    pub beat_secs: Option<f64>,
    /// Song seconds played before A at the start (0-10).
    pub pre_roll: f64,
    /// Each wrap goes to A - pre-roll as well.
    pub pre_roll_every_pass: bool,
    /// Silence between passes (output time for seconds).
    pub gap: Option<GapLen>,
    /// Count-in clicks before the loop, 0-8 (0: off).
    pub count_in: u8,
    /// The count-in plays before every pass.
    pub count_in_every_pass: bool,
}

impl LoopExport {
    pub fn new(region: LoopRegion, passes: u32) -> Self {
        Self {
            region,
            passes,
            crossfade_ms: lento_dsp::loop_reader::LOOP_XFADE_MS,
            beat_secs: None,
            pre_roll: 0.0,
            pre_roll_every_pass: false,
            gap: None,
            count_in: 0,
            count_in_every_pass: false,
        }
    }
}

/// A `LoopReader` that plays `passes` passes and then ends at B. It forwards `take_seam`
/// (gaps and count-ins need it). The last pass must not wrap, so the loop is cleared once
/// `passes - 1` wraps are done.
struct PassSource<'a> {
    reader: LoopReader<RangeSource<'a>>,
    wraps: std::sync::Arc<AtomicU64>,
    channels: usize,
    passes: u64,
    b: u64,
    last: bool,
    /// Frames handed out so far.
    read: u64,
    /// Total frames of the stream, once the end has been reached.
    total: Option<u64>,
}

impl PassSource<'_> {
    fn enter_last(&mut self) {
        if !self.last && self.wraps.load(Ordering::Acquire) + 1 >= self.passes {
            self.reader.set_loop(None);
            self.last = true;
        }
    }

    /// The last pass is within `frames` song frames of B.
    fn near_end(&self, frames: u64) -> bool {
        self.last && self.b.saturating_sub(self.reader.position()) < frames
    }
}

impl Source for PassSource<'_> {
    fn read(&mut self, out: &mut [f32]) -> SourceRead {
        self.enter_last();
        let ch = self.channels;
        let mut want = out.len() / ch;
        if self.last {
            let left = self.b.saturating_sub(self.reader.position()) as usize;
            if left == 0 {
                self.total.get_or_insert(self.read);
                return SourceRead::End;
            }
            want = want.min(left);
        }
        let r = self.reader.read(&mut out[..want * ch]);
        if let SourceRead::Frames(n) = r {
            self.read += n as u64;
        }
        r
    }

    fn take_seam(&mut self) -> Option<Seam> {
        self.reader.take_seam()
    }
}

pub(crate) fn render(
    pcm: &Pcm,
    s: &Settings,
    l: &LoopExport,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Result<Rendered, RenderError> {
    if s.offline_stretch {
        return Err(RenderError::Engine("a loop cannot use the offline stretch"));
    }
    let rate = pcm.sample_rate();
    let channels = pcm.channels() as usize;
    let song_len = wait_length(pcm, cancel)?;
    let to_frame = |t: lento_types::Time| pcm.frame_at(t.secs()).min(song_len);
    let (a, b) = (to_frame(l.region.a()), to_frame(l.region.b()));
    if b <= a || l.passes == 0 {
        return Err(RenderError::EmptyRange);
    }
    let inner = RangeSource {
        pcm: pcm.clone(),
        pos: 0,
        end: song_len,
        channels,
        cancel,
        stopped: false,
    };
    let mut reader = LoopReader::new(inner, rate, channels);
    let wraps = reader.wrap_counter();
    reader.set_crossfade_ms(l.crossfade_ms);
    reader.set_pre_roll(l.pre_roll, l.pre_roll_every_pass);
    reader.set_loop(Some(l.region));
    let st = build_live(rate, channels, s.quality)
        .map_err(|_| RenderError::Engine("cannot create stretcher"))?;
    let src = PassSource {
        reader,
        wraps,
        channels,
        passes: u64::from(l.passes),
        b,
        last: false,
        read: 0,
        total: None,
    };
    let mut chain = Chain::new(src, st);
    chain.set_speed(s.speed);
    chain.set_pitch(s.pitch);
    chain.set_bypass(s.bypass);
    chain.set_limiter(s.limiter);
    s.effects.apply(&mut chain, rate, s.quality, false)?;
    chain.set_gap(l.gap.unwrap_or(GapLen::Seconds(0.0)));
    chain.set_beat_secs(l.beat_secs.unwrap_or(0.0));
    chain.set_count_in(l.count_in, l.count_in_every_pass);
    let started = chain.source_mut().reader.seek_loop_start().is_some();
    if started && l.count_in > 0 {
        chain.start_count_in();
    }
    chain.source_mut().enter_last();

    let speed = s.effective_speed().ratio();
    let estimate = estimate_frames(l, a, b, speed, rate);
    let delay = chain.latency_frames();
    // Frames near the end are produced in small steps so the cut lands on the last frame.
    let near = (2.0 * CHUNK as f64 * speed.max(1.0)) as u64 + 16_384;
    let mut samples: Vec<f32> = Vec::with_capacity((estimate as usize + delay) * channels);
    let mut got = 0usize;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(RenderError::Cancelled);
        }
        let step = if chain.source_mut().near_end(near) {
            32
        } else {
            CHUNK
        };
        samples.resize((got + step) * channels, 0.0);
        let r = chain.process(&mut samples[got * channels..(got + step) * channels]);
        got += r.frames;
        let played = got.saturating_sub(delay) as u64;
        progress(Progress {
            done: played.min(estimate),
            total: estimate,
        });
        let done = chain
            .source_mut()
            .total
            .is_some_and(|t| chain.source_position() >= t as f64);
        if r.ended {
            break;
        }
        if done {
            // The limiter holds back `delay` frames: the last audio is still in it.
            samples.resize((got + delay) * channels, 0.0);
            got += chain.process(&mut samples[got * channels..]).frames;
            break;
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(RenderError::Cancelled);
    }
    samples.truncate(got * channels);
    samples.drain(..(delay * channels).min(samples.len()));
    let frames = samples.len() / channels;
    progress(Progress {
        done: frames as u64,
        total: frames as u64,
    });
    fade(&mut samples, channels, rate, l.count_in == 0, true);
    s.effects.finish(&mut samples, channels, rate);
    Ok(Rendered {
        samples,
        sample_rate: rate,
        channels: channels as u16,
    })
}

/// Rough output length in frames, for progress only.
fn estimate_frames(l: &LoopExport, a: u64, b: u64, speed: f64, rate: u32) -> u64 {
    let n = f64::from(l.passes);
    let pre = (l.pre_roll * f64::from(rate)).min(a as f64);
    let pre_passes = if l.pre_roll_every_pass { n } else { 1.0 };
    let src = n * (b - a) as f64 + pre * pre_passes;
    let beat = l.beat_secs.unwrap_or(0.0);
    let gap = match l.gap {
        Some(GapLen::Seconds(s)) => s,
        Some(GapLen::Beats(k)) => k * beat / speed,
        None => 0.0,
    };
    let clicks = f64::from(l.count_in) * beat / speed;
    let extra = (n - 1.0) * gap.max(if l.count_in_every_pass { clicks } else { 0.0 }) + clicks;
    ((src / speed + extra * f64::from(rate)) as u64).max(1)
}
