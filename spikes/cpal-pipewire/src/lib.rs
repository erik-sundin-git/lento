// SPDX-License-Identifier: GPL-3.0-or-later
//! Draft of the `AudioOutput` abstraction for `crates/audio-out` (M0 spike 3).
//!
//! Shape:
//! - [`AudioOutput`] opens a stream from an [`OutputRequest`] and two callbacks.
//!   The render callback is `rt-critical`. The event callback may also be called on the
//!   audio thread (cpal's ALSA host does this), so it must be RT-safe too: push into a
//!   lock-free queue, nothing else.
//! - Every render call gets a [`Timing`]: the frame counter plus callback and playback
//!   instants on the *stream's* clock. `latency_ns()` is what the playhead estimator
//!   subtracts. It must be read live on every callback, because it changes when the route
//!   changes (we measured 23 ms -> 71 ms when a stream moved to Bluetooth).
//! - [`NullOutput`] is the headless backend for tests: a thread driven by a [`Clock`].
//!   With [`ManualClock`] a test advances time explicitly, so it is deterministic.
//!
//! The cpal backend (not in this file; see `main.rs` for the raw calls) maps:
//! `OutputCallbackInfo::timestamp().{callback,playback}` -> `Timing`,
//! `ErrorKind::Xrun` -> `Event::Xrun`, `DeviceChanged` -> `Event::DeviceChanged`,
//! `DeviceNotAvailable`/`StreamInvalidated` -> `Event::DeviceLost`, others -> `Event::Backend`.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// What the engine asks for. The backend may round; [`OutputStream::config`] says what it got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputRequest {
    /// `None`: use the device's preferred rate (PipeWire graph rate). Never assume the file's.
    pub sample_rate: Option<u32>,
    pub channels: u16,
    /// Frames per callback. `None` is *not* a safe default: cpal's PulseAudio host then
    /// buffers about 2 s. The engine should always pass a value (1024 at 48 kHz).
    pub buffer_frames: Option<u32>,
}

/// What the stream actually runs at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputConfig {
    pub sample_rate: u32,
    pub channels: u16,
    /// Nominal frames per callback. Callbacks may still be shorter or longer (ALSA via the
    /// PulseAudio plugin gives 2/3 of the request, the PulseAudio host gives up to 2x).
    pub buffer_frames: u32,
}

/// Per-callback timing, all on the stream clock (nanoseconds since an arbitrary origin).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Timing {
    /// Frames handed to the device before this callback.
    pub frames_before: u64,
    /// When the callback was invoked.
    pub callback_ns: u64,
    /// Predicted instant the first frame of this buffer reaches the DAC.
    pub playback_ns: u64,
}

impl Timing {
    /// Output latency of this buffer's first frame.
    pub fn latency_ns(&self) -> u64 {
        self.playback_ns.saturating_sub(self.callback_ns)
    }
}

/// Non-sample events from the backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// An underrun the backend noticed. Not every host reports these (cpal's PulseAudio
    /// and PipeWire hosts did not in our tests), so the engine also checks the frame clock.
    Xrun,
    /// The stream was moved to another device and keeps running. Re-read latency.
    DeviceChanged,
    /// The device is gone; the stream must be rebuilt (fall back to default, pause, notify).
    DeviceLost,
    /// Anything else, classified by the backend.
    Backend,
}

pub trait OutputStream: Send {
    fn config(&self) -> OutputConfig;
    fn play(&self);
    fn pause(&self);
    /// Current instant on the stream clock, comparable with [`Timing`] fields.
    fn now_ns(&self) -> u64;
}

/// `rt-critical`: called on the audio thread. Fill `out` (interleaved f32) completely.
pub type RenderFn = Box<dyn FnMut(&mut [f32], &Timing) + Send + 'static>;
/// `rt-critical` as well (may run on the audio thread). Push to a lock-free queue only.
pub type EventFn = Box<dyn FnMut(Event) + Send + 'static>;

pub trait AudioOutput {
    type Stream: OutputStream;
    type Error: std::error::Error;
    fn open(
        &self,
        req: OutputRequest,
        render: RenderFn,
        events: EventFn,
    ) -> Result<Self::Stream, Self::Error>;
}

// ---------------------------------------------------------------------------------------
// Clocks for the null backend.

pub trait Clock: Send + Sync + 'static {
    fn now_ns(&self) -> u64;
    /// Block until `now_ns() >= deadline` or `stop` is set.
    fn wait_until(&self, deadline: u64, stop: &AtomicBool);
}

/// Wall clock (for manual runs and soak tests).
#[derive(Debug)]
pub struct SystemClock(Instant);

impl Default for SystemClock {
    fn default() -> Self {
        Self(Instant::now())
    }
}

impl Clock for SystemClock {
    fn now_ns(&self) -> u64 {
        self.0.elapsed().as_nanos() as u64
    }
    fn wait_until(&self, deadline: u64, stop: &AtomicBool) {
        while !stop.load(Ordering::Acquire) {
            let now = self.now_ns();
            if now >= deadline {
                return;
            }
            std::thread::sleep(Duration::from_nanos((deadline - now).min(5_000_000)));
        }
    }
}

/// A clock that only moves when a test calls [`ManualClock::advance`].
#[derive(Debug, Default)]
pub struct ManualClock {
    now: Mutex<u64>,
    cv: Condvar,
    /// The deadline the driver thread is currently blocked on (0 = not blocked yet).
    waiting_for: AtomicU64,
}

impl ManualClock {
    pub fn advance(&self, d: Duration) {
        let mut n = self.now.lock().expect("clock");
        *n += d.as_nanos() as u64;
        self.cv.notify_all();
    }
    /// Advance in steps and wait until the driver has caught up after each one, so a test
    /// sees every callback that falls inside the interval.
    pub fn advance_and_settle(&self, d: Duration, step: Duration) {
        let mut left = d;
        while !left.is_zero() {
            let s = step.min(left);
            self.advance(s);
            let now = self.now_ns();
            // Settled once the driver blocks on a deadline that lies in the future.
            let t0 = Instant::now();
            while self.waiting_for.load(Ordering::Acquire) <= now
                && t0.elapsed() < Duration::from_secs(1)
            {
                std::thread::yield_now();
            }
            left -= s;
        }
    }
}

impl Clock for ManualClock {
    fn now_ns(&self) -> u64 {
        *self.now.lock().expect("clock")
    }
    fn wait_until(&self, deadline: u64, stop: &AtomicBool) {
        let mut n = self.now.lock().expect("clock");
        while *n < deadline && !stop.load(Ordering::Acquire) {
            self.waiting_for.store(deadline, Ordering::Release);
            n = self
                .cv
                .wait_timeout(n, Duration::from_millis(20))
                .expect("clock")
                .0;
        }
    }
}

// ---------------------------------------------------------------------------------------
// Null backend.

/// Headless output: a thread calls `render` once per buffer period of the given clock and
/// throws the samples away. Reports a fixed, configurable output latency.
pub struct NullOutput<C: Clock> {
    pub clock: Arc<C>,
    pub default_rate: u32,
    pub latency: Duration,
    /// Every `xrun_every`-th callback is reported as an xrun (0 = never). Lets engine tests
    /// exercise the recovery path.
    pub xrun_every: u64,
}

impl<C: Clock> std::fmt::Debug for NullOutput<C> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NullOutput")
            .field("default_rate", &self.default_rate)
            .field("latency", &self.latency)
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub struct NullError;
impl std::fmt::Display for NullError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("null output error")
    }
}
impl std::error::Error for NullError {}

pub struct NullStream<C: Clock> {
    cfg: OutputConfig,
    clock: Arc<C>,
    playing: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl<C: Clock> OutputStream for NullStream<C> {
    fn config(&self) -> OutputConfig {
        self.cfg
    }
    fn play(&self) {
        self.playing.store(true, Ordering::Release);
    }
    fn pause(&self) {
        self.playing.store(false, Ordering::Release);
    }
    fn now_ns(&self) -> u64 {
        self.clock.now_ns()
    }
}

impl<C: Clock> Drop for NullStream<C> {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl<C: Clock> AudioOutput for NullOutput<C> {
    type Stream = NullStream<C>;
    type Error = NullError;

    fn open(
        &self,
        req: OutputRequest,
        mut render: RenderFn,
        mut events: EventFn,
    ) -> Result<NullStream<C>, NullError> {
        if req.channels == 0 || req.buffer_frames == Some(0) {
            return Err(NullError);
        }
        let cfg = OutputConfig {
            sample_rate: req.sample_rate.unwrap_or(self.default_rate),
            channels: req.channels,
            buffer_frames: req.buffer_frames.unwrap_or(1024),
        };
        let clock = self.clock.clone();
        let playing = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let (p2, s2, c2) = (playing.clone(), stop.clone(), clock.clone());
        let latency_ns = self.latency.as_nanos() as u64;
        let xrun_every = self.xrun_every;
        let start = clock.now_ns();
        let thread = std::thread::Builder::new()
            .name("null-audio-out".into())
            .spawn(move || {
                // Allocated once, before the loop: the loop itself is allocation free.
                let mut buf = vec![0f32; cfg.buffer_frames as usize * cfg.channels as usize];
                let period_ns = cfg.buffer_frames as u64 * 1_000_000_000 / cfg.sample_rate as u64;
                let mut frames: u64 = 0;
                let mut n: u64 = 0;
                let mut next = start;
                while !s2.load(Ordering::Acquire) {
                    c2.wait_until(next, &s2);
                    if s2.load(Ordering::Acquire) {
                        break;
                    }
                    let t = Timing {
                        frames_before: frames,
                        callback_ns: next,
                        playback_ns: next + latency_ns,
                    };
                    if p2.load(Ordering::Acquire) {
                        render(&mut buf, &t);
                        frames += cfg.buffer_frames as u64;
                        n += 1;
                        if xrun_every > 0 && n % xrun_every == 0 {
                            events(Event::Xrun);
                        }
                    }
                    next += period_ns;
                }
            })
            .map_err(|_| NullError)?;
        Ok(NullStream {
            cfg,
            clock,
            playing,
            stop,
            thread: Some(thread),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;

    fn req(frames: u32) -> OutputRequest {
        OutputRequest {
            sample_rate: None,
            channels: 2,
            buffer_frames: Some(frames),
        }
    }

    #[test]
    fn null_output_runs_on_manual_clock() {
        let clock = Arc::new(ManualClock::default());
        let out = NullOutput {
            clock: clock.clone(),
            default_rate: 48_000,
            latency: Duration::from_millis(20),
            xrun_every: 0,
        };
        let log = Arc::new(Mutex::new(Vec::<Timing>::new()));
        let l2 = log.clone();
        let s = out
            .open(
                req(480),
                Box::new(move |buf, t| {
                    assert_eq!(buf.len(), 960);
                    l2.lock().expect("log").push(*t);
                }),
                Box::new(|_| {}),
            )
            .expect("open");
        assert_eq!(s.config().sample_rate, 48_000);
        s.play();
        // 480 frames at 48 kHz = 10 ms. One second -> 100 callbacks (+1 at t=0).
        clock.advance_and_settle(Duration::from_secs(1), Duration::from_millis(5));
        drop(s);
        let v = log.lock().expect("log");
        assert!((100..=101).contains(&v.len()), "got {} callbacks", v.len());
        for (i, t) in v.iter().enumerate() {
            assert_eq!(t.frames_before, i as u64 * 480);
            assert_eq!(t.callback_ns, i as u64 * 10_000_000);
            assert_eq!(t.latency_ns(), 20_000_000);
        }
    }

    #[test]
    fn pause_stops_frame_clock_and_xruns_are_reported() {
        let clock = Arc::new(ManualClock::default());
        let out = NullOutput {
            clock: clock.clone(),
            default_rate: 44_100,
            latency: Duration::ZERO,
            xrun_every: 10,
        };
        let calls = Arc::new(AtomicU32::new(0));
        let xruns = Arc::new(AtomicU32::new(0));
        let (c2, x2) = (calls.clone(), xruns.clone());
        let s = out
            .open(
                req(441),
                Box::new(move |_, _| {
                    c2.fetch_add(1, Ordering::Relaxed);
                }),
                Box::new(move |e| {
                    if e == Event::Xrun {
                        x2.fetch_add(1, Ordering::Relaxed);
                    }
                }),
            )
            .expect("open");
        clock.advance_and_settle(Duration::from_millis(100), Duration::from_millis(5));
        assert_eq!(
            calls.load(Ordering::Relaxed),
            0,
            "paused stream must not render"
        );
        s.play();
        clock.advance_and_settle(Duration::from_millis(500), Duration::from_millis(5));
        let n = calls.load(Ordering::Relaxed);
        assert!((50..=51).contains(&n), "got {n}");
        assert_eq!(xruns.load(Ordering::Relaxed), n / 10);
    }

    #[test]
    fn system_clock_smoke() {
        let out = NullOutput {
            clock: Arc::new(SystemClock::default()),
            default_rate: 48_000,
            latency: Duration::from_millis(5),
            xrun_every: 0,
        };
        let calls = Arc::new(AtomicU32::new(0));
        let c2 = calls.clone();
        let s = out
            .open(
                req(480),
                Box::new(move |_, _| {
                    c2.fetch_add(1, Ordering::Relaxed);
                }),
                Box::new(|_| {}),
            )
            .expect("open");
        s.play();
        std::thread::sleep(Duration::from_millis(105));
        drop(s);
        let n = calls.load(Ordering::Relaxed);
        assert!((9..=13).contains(&n), "got {n}");
    }
}
