// SPDX-License-Identifier: GPL-3.0-or-later
//! Drives `dsp::Chain` over a decoded song, faster than real time.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use lento_decode::{Pcm, WaitStatus};
use lento_dsp::stretch::{
    LIVE_BLOCK, ProcessMode, RubberBand, RubberBandEngine, StretchConfig, Stretcher, build_live,
};
use lento_dsp::{Chain, SeekSource, Source, SourceRead};

use crate::{Progress, RANGE_FADE_MS, RenderError, Rendered, Settings};

/// Block size of the opt-in studied offline mode.
const OFFLINE_BLOCK: usize = 1024;
/// Output frames per progress/cancel check: whole live blocks, so the chain is driven on
/// the same grid as playback.
pub(crate) const CHUNK: usize = 8 * LIVE_BLOCK;
pub(crate) const POLL: Duration = Duration::from_millis(100);

/// Reads `[pos, end)` of a `Pcm`, blocking while the decode catches up. Never busy-spins.
pub(crate) struct RangeSource<'a> {
    pub(crate) pcm: Pcm,
    pub(crate) pos: u64,
    pub(crate) end: u64,
    pub(crate) channels: usize,
    pub(crate) cancel: &'a AtomicBool,
    /// Set when decoding stopped before `end`.
    pub(crate) stopped: bool,
}

impl SeekSource for RangeSource<'_> {
    fn seek(&mut self, frame: u64) {
        self.pos = frame.min(self.end);
    }
}

impl Source for RangeSource<'_> {
    fn read(&mut self, out: &mut [f32]) -> SourceRead {
        let want = (out.len() / self.channels).min((self.end - self.pos) as usize);
        if want == 0 {
            return SourceRead::End;
        }
        loop {
            let n = self.pcm.read(self.pos, &mut out[..want * self.channels]);
            if n > 0 {
                self.pos += n as u64;
                return SourceRead::Frames(n);
            }
            if self.cancel.load(Ordering::Relaxed) {
                return SourceRead::End;
            }
            match self.pcm.wait_ready(self.pos, POLL) {
                WaitStatus::Ready | WaitStatus::TimedOut => {}
                WaitStatus::End => {
                    self.stopped = true;
                    return SourceRead::End;
                }
            }
        }
    }
}

pub fn render(
    pcm: &Pcm,
    s: &Settings,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(Progress),
) -> Result<Rendered, RenderError> {
    if let Some(l) = &s.loop_export {
        return crate::looping::render(pcm, s, l, cancel, progress);
    }
    let rate = pcm.sample_rate();
    let channels = pcm.channels() as usize;
    let song_len = wait_length(pcm, cancel)?;
    let (start, end) = match s.range {
        None => (0, song_len),
        Some((from, to)) => (
            pcm.frame_at(from.secs()).min(song_len),
            to.map_or(song_len, |t| pcm.frame_at(t.secs()).min(song_len)),
        ),
    };
    if end <= start {
        return Err(RenderError::EmptyRange);
    }
    let len = end - start;
    let dry = s.bypass;
    let target = if dry {
        len as usize
    } else {
        (len as f64 / s.speed.ratio()).round() as usize
    };

    let mk = || RangeSource {
        pcm: pcm.clone(),
        pos: start,
        end,
        channels,
        cancel,
        stopped: false,
    };
    let (mut chain, total) = if s.offline_stretch {
        let cfg = StretchConfig {
            sample_rate: rate,
            channels,
            max_block: OFFLINE_BLOCK,
            mode: ProcessMode::Offline,
        };
        let st = RubberBand::new(cfg, RubberBandEngine::for_quality(s.quality))
            .map_err(|_| RenderError::Engine("cannot create stretcher"))?;
        (Chain::new(mk(), st), len + target as u64)
    } else {
        // The same warmed real-time stretcher and block grid as live playback (ADR 0001 §5).
        let st = build_live(rate, channels, s.quality)
            .map_err(|_| RenderError::Engine("cannot create stretcher"))?;
        (Chain::new(mk(), st), target as u64)
    };
    // Fixed for the whole render; in offline mode they must go in before `study`.
    chain.set_speed(s.speed);
    chain.set_pitch(s.pitch);
    chain.set_bypass(s.bypass);
    chain.set_limiter(s.limiter);
    s.effects
        .apply(&mut chain, rate, s.quality, s.offline_stretch)?;
    let base = total - target as u64;
    if s.offline_stretch {
        let st = chain.stretcher_mut();
        st.set_expected_input_duration(len as usize);
        study(st, mk(), channels, cancel, &mut |done| {
            progress(Progress { done, total });
        })?;
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(RenderError::Cancelled);
    }
    let delay = chain.latency_frames();
    let need = delay + target;
    let mut samples = vec![0.0f32; need * channels];
    let mut got = 0usize;
    while got < need {
        if cancel.load(Ordering::Relaxed) {
            return Err(RenderError::Cancelled);
        }
        let n = CHUNK.min(need - got);
        let r = chain.process(&mut samples[got * channels..(got + n) * channels]);
        got += r.frames;
        progress(Progress {
            done: base + got.saturating_sub(delay).min(target) as u64,
            total,
        });
        if r.ended {
            break;
        }
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(RenderError::Cancelled);
    }
    if chain.source_mut().stopped {
        return Err(RenderError::SourceStopped);
    }
    samples.truncate(got * channels);
    samples.drain(..(delay * channels).min(samples.len()));
    debug_assert!(
        samples.len() >= target * channels,
        "chain ended {} frames short",
        target - samples.len() / channels
    );
    samples.resize(target * channels, 0.0);
    if s.range.is_some() {
        fade_ends(&mut samples, channels, rate);
    }
    s.effects.finish(&mut samples, channels, rate);
    Ok(Rendered {
        samples,
        sample_rate: rate,
        channels: channels as u16,
    })
}

/// Total frames, waiting for a running decode to finish.
pub(crate) fn wait_length(pcm: &Pcm, cancel: &AtomicBool) -> Result<u64, RenderError> {
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(RenderError::Cancelled);
        }
        if pcm.is_complete() {
            return Ok(pcm.length().unwrap_or(pcm.frames_ready()));
        }
        if pcm.is_stopped() {
            return Err(RenderError::SourceStopped);
        }
        pcm.wait_ready(u64::MAX - 1, POLL);
    }
}

/// Feed the whole range to the offline engine (it needs to see the input before processing).
fn study(
    st: &mut RubberBand,
    mut src: RangeSource,
    channels: usize,
    cancel: &AtomicBool,
    progress: &mut dyn FnMut(u64),
) -> Result<(), RenderError> {
    let mut done = 0u64;
    let mut inter = vec![0.0f32; OFFLINE_BLOCK * channels];
    let mut planar = vec![vec![0.0f32; OFFLINE_BLOCK]; channels];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(RenderError::Cancelled);
        }
        let (n, last) = match src.read(&mut inter) {
            SourceRead::Frames(n) => (n, src.pos >= src.end),
            _ => (0, true),
        };
        for f in 0..n {
            for (c, p) in planar.iter_mut().enumerate() {
                p[f] = inter[f * channels + c];
            }
        }
        let refs: Vec<&[f32]> = planar.iter().map(|p| &p[..n]).collect();
        st.study(&refs, last);
        done += n as u64;
        progress(done);
        if last {
            return Ok(());
        }
    }
}

/// 5 ms raised-cosine fades at both ends (SPEC-EXP-020 AC3).
fn fade_ends(samples: &mut [f32], channels: usize, rate: u32) {
    fade(samples, channels, rate, true, true);
}

/// The fade at the start and/or the end of `samples`.
pub(crate) fn fade(samples: &mut [f32], channels: usize, rate: u32, start: bool, end: bool) {
    let frames = samples.len() / channels;
    let n = ((RANGE_FADE_MS / 1000.0 * f64::from(rate)).round() as usize).min(frames / 2);
    for i in 0..n {
        let g = (0.5 - 0.5 * (std::f64::consts::PI * (i as f64 + 0.5) / n as f64).cos()) as f32;
        for c in 0..channels {
            if start {
                samples[i * channels + c] *= g;
            }
            if end {
                samples[(frames - 1 - i) * channels + c] *= g;
            }
        }
    }
}
