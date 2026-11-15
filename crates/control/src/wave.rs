// SPDX-License-Identifier: GPL-3.0-or-later

//! Waveform data for the frontends (ADR 0004 §3, SPEC-GUI-002).
//!
//! [`WaveSource`] follows the engine's current song: a background thread folds the decoded
//! audio into a [`PeakPyramid`] about one second at a time while the song decodes, and
//! [`WaveSource::columns`] answers a view at any zoom: pyramid buckets at 64 frames per
//! pixel or more, raw samples below that, single samples below one frame per pixel.

use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

use slowdown_engine::{Engine, Pcm, PeakPyramid};

/// How long the fill thread sleeps when it has caught up with the decoder.
const POLL: Duration = Duration::from_millis(10);
/// Capacity guess when the container gives no length: 10 minutes (grown when exceeded).
const GUESS_SECS: u64 = 600;

/// What [`WaveSource::columns`] wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaveColumns {
    /// `out` has `width` `(min, max)` columns (over all channels); the first `n` hold
    /// data, the rest are `(0.0, 0.0)` (not decoded yet, or past the end). Draw bars.
    Bars(usize),
    /// Fewer frames than pixels: `out[k]` is `(min, max)` over the channels of frame
    /// `first + k` (at `(first + k) / sample_rate` seconds), `out.len()` frames. It starts
    /// one frame before the view and ends one after it where those exist, so a polyline
    /// through them reaches both edges.
    Samples { first: u64 },
}

/// The pyramid of the current song, filled on a background thread.
#[derive(Default)]
pub struct WaveSource {
    song: Option<Fill>,
    /// The engine song counter [`WaveSource::sync`] last saw (0: no song).
    key: u64,
    /// Interleaved samples for the raw paths, reused between calls.
    scratch: Vec<f32>,
}

struct Fill {
    pcm: Pcm,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

/// State shared with the fill thread.
struct Shared {
    /// Replaced (by a larger one, already caught up) when the length hint was low.
    pyramid: Mutex<Arc<PeakPyramid>>,
    stop: AtomicBool,
    rebuilds: AtomicU32,
}

impl Shared {
    fn pyramid(&self) -> Arc<PeakPyramid> {
        self.pyramid
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl WaveSource {
    pub fn new() -> Self {
        Self::default()
    }

    /// Follow the engine's current song: starts over when a new song is loaded and stops
    /// after `Unload`. Cheap; call it once per frame or tick.
    pub fn sync(&mut self, engine: &Engine) {
        let snap = engine.snapshot();
        let key = if snap.state.has_song() { snap.song } else { 0 };
        if key != self.key {
            self.key = key;
            self.set_song(if key == 0 { None } else { engine.song_pcm() });
        }
    }

    /// Show `pcm` (or nothing). Stops and joins the previous song's fill thread first.
    pub fn set_song(&mut self, pcm: Option<Pcm>) {
        self.stop();
        if let Some(pcm) = pcm {
            let hint = pcm.length().unwrap_or_else(|| {
                (u64::from(pcm.sample_rate()) * GUESS_SECS).max(pcm.frames_ready())
            });
            self.start(pcm, hint);
        }
    }

    /// Starts filling a pyramid sized for `hint` frames (grown when the song is longer).
    pub(crate) fn start(&mut self, pcm: Pcm, hint: u64) {
        let ch = usize::from(pcm.channels()).max(1);
        let shared = Arc::new(Shared {
            pyramid: Mutex::new(Arc::new(PeakPyramid::new(ch, hint))),
            stop: AtomicBool::new(false),
            rebuilds: AtomicU32::new(0),
        });
        let (p, s) = (pcm.clone(), shared.clone());
        let thread = std::thread::Builder::new()
            .name("wave-fill".into())
            .spawn(move || fill(&p, &s))
            .ok();
        self.song = Some(Fill {
            pcm,
            shared,
            thread,
        });
    }

    fn stop(&mut self) {
        if let Some(mut f) = self.song.take() {
            f.shared.stop.store(true, Ordering::Release);
            if let Some(t) = f.thread.take() {
                let _ = t.join();
            }
        }
    }

    /// The song shown, if any.
    pub fn pcm(&self) -> Option<&Pcm> {
        self.song.as_ref().map(|f| &f.pcm)
    }

    /// The current pyramid (it may be replaced by a larger one while the song decodes).
    pub fn pyramid(&self) -> Option<Arc<PeakPyramid>> {
        self.song.as_ref().map(|f| f.shared.pyramid())
    }

    /// Frames in the pyramid so far (0 with no song); redraw when it changes.
    pub fn valid_frames(&self) -> u64 {
        self.pyramid().map_or(0, |p| p.valid_frames())
    }

    /// True while the fill thread runs (the song is still decoding or being folded in).
    pub fn is_filling(&self) -> bool {
        self.song
            .as_ref()
            .and_then(|f| f.thread.as_ref())
            .is_some_and(|t| !t.is_finished())
    }

    /// How often the pyramid was rebuilt because the length hint was low.
    pub fn rebuilds(&self) -> u32 {
        self.song
            .as_ref()
            .map_or(0, |f| f.shared.rebuilds.load(Ordering::Relaxed))
    }

    /// The waveform of `view` (seconds of the song) at `width` pixels, written to `out`
    /// (resized). At 64 frames per pixel or more it reads the pyramid, below that raw
    /// samples (exact min/max per column), and below one frame per pixel single samples.
    /// No song, no width or an empty view give `Bars(0)` and an empty `out`.
    pub fn columns(
        &mut self,
        view: Range<f64>,
        width: usize,
        out: &mut Vec<(f32, f32)>,
    ) -> WaveColumns {
        out.clear();
        let Some(f) = &self.song else {
            return WaveColumns::Bars(0);
        };
        let rate = f64::from(f.pcm.sample_rate());
        let frame = |s: f64| (s * rate).round().max(0.0) as u64;
        let (start, end) = (frame(view.start), frame(view.end));
        let span = end.saturating_sub(start);
        if width == 0 || span == 0 {
            return WaveColumns::Bars(0);
        }
        let w = width as u64;
        if span >= w * PeakPyramid::bucket_frames(0) {
            out.resize(width, (0.0, 0.0));
            let n = f.shared.pyramid().columns(start, end, width, out);
            return WaveColumns::Bars(n);
        }
        let ch = usize::from(f.pcm.channels()).max(1);
        if span >= w {
            let got = read(&f.pcm, start, span, ch, &mut self.scratch) as u64;
            out.resize(width, (0.0, 0.0));
            let mut n = 0;
            for (i, o) in out.iter_mut().enumerate() {
                let i = i as u64;
                let (a, b) = (i * span / w, ((i + 1) * span / w).min(got));
                if a >= got {
                    break;
                }
                *o = min_max(&self.scratch[a as usize * ch..b as usize * ch]);
                n += 1;
            }
            return WaveColumns::Bars(n);
        }
        let first = start.saturating_sub(1);
        let got = read(&f.pcm, first, end + 1 - first, ch, &mut self.scratch);
        out.extend(self.scratch[..got * ch].chunks_exact(ch).map(min_max));
        WaveColumns::Samples { first }
    }
}

impl std::fmt::Debug for WaveSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WaveSource")
            .field("song", &self.key)
            .field("valid_frames", &self.valid_frames())
            .field("filling", &self.is_filling())
            .finish()
    }
}

impl Drop for WaveSource {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Reads up to `frames` frames from `start` into `buf` (resized); returns frames read.
fn read(pcm: &Pcm, start: u64, frames: u64, ch: usize, buf: &mut Vec<f32>) -> usize {
    buf.resize(frames as usize * ch, 0.0);
    pcm.read(start, buf)
}

/// `(min, max)` over interleaved frames, all channels.
fn min_max(samples: &[f32]) -> (f32, f32) {
    samples
        .iter()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), &s| {
            (lo.min(s), hi.max(s))
        })
}

/// The fill thread: folds each decoded second into the pyramid, following the decoder,
/// until the song ends or a stop is asked.
fn fill(pcm: &Pcm, shared: &Shared) {
    let ch = usize::from(pcm.channels()).max(1);
    let chunk = u64::from(pcm.sample_rate()).max(1);
    let mut buf = vec![0.0; chunk as usize * ch];
    let mut py = shared.pyramid();
    let mut pos = 0;
    while !shared.stop.load(Ordering::Acquire) {
        // Checked before the read, so frames published with the end are not missed.
        let ended = pcm.is_complete() || pcm.is_stopped();
        let got = pcm.read(pos, &mut buf);
        if got == 0 {
            if ended {
                return;
            }
            // Sleeps until the decoder publishes more (or POLL passes, so stop is seen).
            let _ = pcm.wait_ready(pos + 1, POLL);
            continue;
        }
        if py.fill(pos, &buf[..got * ch]) < got as u64 {
            // The length hint was low (a VBR estimate): build a larger pyramid, catch it
            // up, then swap it in, so the view never shows a flat tail.
            let need = pos + got as u64;
            let cap = match pcm.length() {
                Some(len) if pcm.is_complete() => len.max(need),
                len => need.max(len.unwrap_or(0)) * 3 / 2,
            };
            let Some(new) = refill(pcm, shared, cap, need, &mut buf) else {
                return;
            };
            py = Arc::new(new);
            *shared
                .pyramid
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = py.clone();
            shared.rebuilds.fetch_add(1, Ordering::Relaxed);
        }
        pos += got as u64;
    }
}

/// A new pyramid of `cap` frames holding frames `0..need`; `None` if stopped meanwhile.
fn refill(pcm: &Pcm, shared: &Shared, cap: u64, need: u64, buf: &mut [f32]) -> Option<PeakPyramid> {
    let ch = usize::from(pcm.channels()).max(1);
    let py = PeakPyramid::new(ch, cap);
    let mut pos = 0;
    while pos < need {
        if shared.stop.load(Ordering::Acquire) {
            return None;
        }
        let want = ((need - pos) as usize).min(buf.len() / ch);
        let got = pcm.read(pos, &mut buf[..want * ch]);
        if got == 0 {
            break;
        }
        py.fill(pos, &buf[..got * ch]);
        pos += got as u64;
    }
    Some(py)
}
