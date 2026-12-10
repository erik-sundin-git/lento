// SPDX-License-Identifier: GPL-3.0-or-later
//! Headless backend: a thread calls the render function once per buffer period of a [`Clock`]
//! and throws the samples away.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::monitor::{Callback, EventPoller, Shared, event_queue};
use crate::{
    AudioOutput, Event, OutputConfig, OutputError, OutputRequest, OutputStream, RenderFn,
    XrunSource,
};

/// Time source for the null backend.
pub trait Clock: Send + Sync + 'static {
    /// Nanoseconds since an arbitrary origin.
    fn now_ns(&self) -> u64;
    /// Block until `now_ns() >= deadline` or `stop` is set.
    fn wait_until(&self, deadline: u64, stop: &AtomicBool);
}

/// Wall clock, for manual runs and soak tests.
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
    /// The deadline the driver thread is blocked on (0 = not blocked yet).
    waiting_for: AtomicU64,
}

impl ManualClock {
    /// Move time forward by `d` and wake the driver.
    pub fn advance(&self, d: Duration) {
        let mut n = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        *n += d.as_nanos() as u64;
        self.cv.notify_all();
    }

    /// Advance in steps of `step`, waiting after each one until the driver has caught up, so
    /// a test sees every callback that falls inside the interval.
    ///
    /// Panics if the driver has not caught up within 10 s of wall time (a stuck or dead
    /// driver thread), rather than silently letting the test continue.
    pub fn advance_and_settle(&self, d: Duration, step: Duration) {
        let mut left = d;
        while !left.is_zero() {
            let s = step.min(left);
            self.advance(s);
            let now = self.now_ns();
            let t0 = Instant::now();
            while self.waiting_for.load(Ordering::Acquire) <= now {
                assert!(
                    t0.elapsed() < Duration::from_secs(10),
                    "ManualClock: the driver thread did not reach t = {now} ns within 10 s"
                );
                std::thread::yield_now();
            }
            left -= s;
        }
    }
}

impl Clock for ManualClock {
    fn now_ns(&self) -> u64 {
        *self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn wait_until(&self, deadline: u64, stop: &AtomicBool) {
        let mut n = self.now.lock().unwrap_or_else(PoisonError::into_inner);
        while *n < deadline && !stop.load(Ordering::Acquire) {
            self.waiting_for.store(deadline, Ordering::Release);
            n = self
                .cv
                .wait_timeout(n, Duration::from_millis(20))
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

/// Headless output with a fixed, configurable latency.
#[derive(Debug)]
pub struct NullOutput<C: Clock> {
    /// Drives the callbacks.
    pub clock: Arc<C>,
    /// Rate used when the request leaves it open.
    pub default_rate: u32,
    /// Reported `playback - callback`.
    pub latency: Duration,
    /// Every n-th callback is reported as a host xrun (0 = never).
    pub xrun_every: u64,
    /// The device names it pretends to have, default first. Empty: no device at all, so
    /// `open` and `select_device` fail with [`OutputError::NoDevice`].
    pub devices: Vec<String>,
}

impl<C: Clock> NullOutput<C> {
    /// 48 kHz, 20 ms latency, no injected xruns.
    pub fn new(clock: Arc<C>) -> Self {
        Self {
            clock,
            default_rate: 48_000,
            latency: Duration::from_millis(20),
            xrun_every: 0,
            devices: vec!["null".to_owned()],
        }
    }
}

/// A [`NullOutput`] stream. Dropping it stops the driver thread.
#[derive(Debug)]
pub struct NullStream<C: Clock> {
    cfg: OutputConfig,
    clock: Arc<C>,
    shared: Arc<Shared>,
    poller: EventPoller,
    stall: Arc<AtomicU32>,
    hung: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl<C: Clock> NullStream<C> {
    /// Simulate an underrun: skip the next `periods` callbacks while time runs on.
    pub fn stall(&self, periods: u32) {
        self.stall.fetch_add(periods, Ordering::AcqRel);
    }

    /// Simulate a vanished device: stop calling back (`true`) or resume (`false`).
    pub fn set_hung(&self, hung: bool) {
        self.hung.store(hung, Ordering::Release);
    }
}

impl<C: Clock> OutputStream for NullStream<C> {
    fn config(&self) -> OutputConfig {
        self.cfg
    }
    fn play(&self) -> Result<(), OutputError> {
        self.shared.on_play(self.clock.now_ns());
        Ok(())
    }
    fn pause(&self) -> Result<(), OutputError> {
        self.shared.on_pause();
        Ok(())
    }
    fn now_ns(&self) -> u64 {
        self.clock.now_ns()
    }
    fn latency_ns(&self) -> u64 {
        self.shared.latency_ns()
    }
    fn poll_event(&mut self) -> Option<Event> {
        self.poller.poll(self.clock.now_ns())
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

    fn open(&self, req: OutputRequest, render: RenderFn) -> Result<NullStream<C>, OutputError> {
        if self.devices.is_empty() {
            return Err(OutputError::NoDevice);
        }
        let rate = req.sample_rate.unwrap_or(self.default_rate);
        if req.channels == 0 || req.buffer_frames == 0 || rate == 0 {
            return Err(OutputError::UnsupportedConfig(format!("{req:?}")));
        }
        let cfg = OutputConfig {
            sample_rate: rate,
            channels: req.channels,
            buffer_frames: req.buffer_frames,
        };
        let shared = Arc::new(Shared::default());
        let (mut sink, poller) = event_queue(&shared);
        let mut cb = Callback::new(
            render,
            shared.clone(),
            rate,
            cfg.buffer_frames,
            cfg.channels,
        );
        let stall = Arc::new(AtomicU32::new(0));
        let hung = Arc::new(AtomicBool::new(false));
        let stop = Arc::new(AtomicBool::new(false));
        let (c2, sh2, st2, h2, s2) = (
            self.clock.clone(),
            shared.clone(),
            stall.clone(),
            hung.clone(),
            stop.clone(),
        );
        let latency_ns = self.latency.as_nanos() as u64;
        let xrun_every = self.xrun_every;
        let start = self.clock.now_ns();
        let thread = std::thread::Builder::new()
            .name("null-audio-out".into())
            .spawn(move || {
                // Allocated once, before the loop: the loop itself is allocation free.
                let mut buf = vec![0f32; cfg.buffer_frames as usize * cfg.channels as usize];
                let period_ns = cfg.buffer_frames as u64 * 1_000_000_000 / rate as u64;
                let (mut next, mut n) = (start, 0u64);
                if std::env::var_os("DIAG_LATE_DRIVER").is_some() {
                    std::thread::sleep(Duration::from_secs(8));
                }
                while !s2.load(Ordering::Acquire) {
                    c2.wait_until(next, &s2);
                    // Only this thread decrements `stall`, so load-then-subtract cannot underflow.
                    let stalled = st2.load(Ordering::Acquire) > 0;
                    if stalled {
                        st2.fetch_sub(1, Ordering::AcqRel);
                    }
                    let skip = stalled || h2.load(Ordering::Acquire);
                    if sh2.is_playing() && !skip && !s2.load(Ordering::Acquire) {
                        cb.run(&mut buf, next, next + latency_ns);
                        n += 1;
                        if xrun_every > 0 && n % xrun_every == 0 {
                            sink.push(Event::Xrun {
                                source: XrunSource::Backend,
                                count: 1,
                            });
                        }
                    }
                    next += period_ns;
                }
            })
            .map_err(|e| OutputError::Backend(e.to_string()))?;
        Ok(NullStream {
            cfg,
            clock: self.clock.clone(),
            shared,
            poller,
            stall,
            hung,
            stop,
            thread: Some(thread),
        })
    }

    /// Checks the name against [`NullOutput::devices`]; every device behaves the same.
    fn select_device(&mut self, name: Option<&str>) -> Result<(), OutputError> {
        match name {
            _ if self.devices.is_empty() => Err(OutputError::NoDevice),
            Some(n) if !self.devices.iter().any(|d| d == n) => Err(OutputError::UnknownDevice {
                name: n.to_owned(),
                available: self.devices.clone(),
            }),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Timing;

    #[test]
    fn device_selection_checks_the_names() {
        let mut out = NullOutput::new(Arc::new(ManualClock::default()));
        out.devices = vec!["a".into(), "b".into()];
        assert!(out.select_device(None).is_ok());
        assert!(out.select_device(Some("b")).is_ok());
        let e = out.select_device(Some("c")).expect_err("unknown");
        assert_eq!(
            e.to_string(),
            "no audio output device named \"c\"; available: a, b"
        );
        out.devices.clear();
        assert!(matches!(
            out.select_device(None),
            Err(OutputError::NoDevice)
        ));
        assert!(matches!(
            out.open(req(480), Box::new(|_, _| {})),
            Err(OutputError::NoDevice)
        ));
    }

    const STEP: Duration = Duration::from_millis(5);

    fn req(frames: u32) -> OutputRequest {
        OutputRequest {
            buffer_frames: frames,
            ..OutputRequest::default()
        }
    }

    fn drain(s: &mut NullStream<ManualClock>) -> Vec<Event> {
        std::iter::from_fn(|| s.poll_event()).collect()
    }

    #[test]
    fn null_output_timing_on_manual_clock() {
        let clock = Arc::new(ManualClock::default());
        let log = Arc::new(Mutex::new(Vec::<Timing>::with_capacity(256)));
        let l2 = log.clone();
        let mut s = NullOutput::new(clock.clone())
            .open(
                req(480),
                Box::new(move |buf, t| {
                    assert_eq!(buf.len(), 960);
                    if let Ok(mut v) = l2.try_lock() {
                        v.push(*t);
                    }
                }),
            )
            .expect("open");
        assert_eq!(s.config().sample_rate, 48_000);
        s.play().expect("play");
        // 480 frames at 48 kHz = 10 ms: one second gives 100 callbacks (+1 at t = 0).
        clock.advance_and_settle(Duration::from_secs(1), STEP);
        assert_eq!(drain(&mut s), vec![], "a steady stream has no events");
        assert_eq!(s.latency_ns(), 20_000_000);
        drop(s);
        let v = log.lock().expect("log");
        assert!((99..=101).contains(&v.len()), "got {} callbacks", v.len());
        // The t = 0 callback may race with `play`; everything after it is exact.
        let t0 = v[0].callback_ns;
        assert!(t0 <= 10_000_000);
        for (i, t) in v.iter().enumerate() {
            assert_eq!(t.frames_before, i as u64 * 480);
            assert_eq!(t.callback_ns, t0 + i as u64 * 10_000_000);
            assert_eq!(t.latency_ns(), 20_000_000);
        }
    }

    #[test]
    fn paused_stream_does_not_render_and_host_xruns_are_reported() {
        let clock = Arc::new(ManualClock::default());
        let out = NullOutput {
            xrun_every: 10,
            ..NullOutput::new(clock.clone())
        };
        let calls = Arc::new(AtomicU32::new(0));
        let c2 = calls.clone();
        let mut s = out
            .open(
                req(480),
                Box::new(move |_, _| {
                    c2.fetch_add(1, Ordering::Relaxed);
                }),
            )
            .expect("open");
        clock.advance_and_settle(Duration::from_millis(800), STEP);
        assert_eq!(calls.load(Ordering::Relaxed), 0, "paused stream rendered");
        assert_eq!(drain(&mut s), vec![], "a paused stream is never lost");
        s.play().expect("play");
        clock.advance_and_settle(Duration::from_millis(500), STEP);
        let n = calls.load(Ordering::Relaxed);
        assert!((50..=51).contains(&n), "got {n}");
        let xruns = Event::Xrun {
            source: XrunSource::Backend,
            count: n / 10,
        };
        assert_eq!(drain(&mut s), vec![xruns]);
    }

    #[test]
    fn stalled_callbacks_are_frame_clock_xruns() {
        let clock = Arc::new(ManualClock::default());
        let mut s = NullOutput::new(clock.clone())
            .open(req(480), Box::new(|_, _| {}))
            .expect("open");
        s.play().expect("play");
        clock.advance_and_settle(Duration::from_millis(200), STEP);
        s.stall(10); // 100 ms of device time without our frames
        clock.advance_and_settle(Duration::from_millis(300), STEP);
        let xrun = Event::Xrun {
            source: XrunSource::FrameClock,
            count: 1,
        };
        assert_eq!(drain(&mut s), vec![xrun]);
    }

    #[test]
    fn no_callbacks_for_500_ms_means_device_lost() {
        let clock = Arc::new(ManualClock::default());
        let mut s = NullOutput::new(clock.clone())
            .open(req(480), Box::new(|_, _| {}))
            .expect("open");
        s.play().expect("play");
        clock.advance_and_settle(Duration::from_millis(100), STEP);
        s.set_hung(true);
        clock.advance_and_settle(Duration::from_millis(450), STEP);
        assert_eq!(drain(&mut s), vec![], "450 ms is not lost yet");
        clock.advance_and_settle(Duration::from_millis(100), STEP);
        assert_eq!(drain(&mut s), vec![Event::DeviceLost]);
        clock.advance_and_settle(Duration::from_millis(600), STEP);
        assert_eq!(drain(&mut s), vec![], "reported once");
    }

    /// Review #1: the watchdog re-arms when callbacks resume and on `play`, without needing
    /// a poll while paused.
    #[test]
    fn device_loss_is_reported_again_after_recovery() {
        let clock = Arc::new(ManualClock::default());
        let mut s = NullOutput::new(clock.clone())
            .open(req(480), Box::new(|_, _| {}))
            .expect("open");
        let hang_until_lost = |s: &mut NullStream<ManualClock>| {
            s.set_hung(true);
            clock.advance_and_settle(Duration::from_millis(600), STEP);
            assert_eq!(drain(s), vec![Event::DeviceLost]);
        };
        s.play().expect("play");
        clock.advance_and_settle(Duration::from_millis(100), STEP);
        hang_until_lost(&mut s);
        s.set_hung(false); // recover: callbacks resume
        clock.advance_and_settle(Duration::from_millis(100), STEP);
        let gap = Event::Xrun {
            source: XrunSource::FrameClock,
            count: 1,
        };
        assert_eq!(drain(&mut s), vec![gap], "the hang itself was a dropout");
        hang_until_lost(&mut s);
        // Pause and play with no poll in between, still hung: lost again after 500 ms.
        s.pause().expect("pause");
        s.play().expect("play");
        hang_until_lost(&mut s);
    }

    #[test]
    fn system_clock_smoke() {
        let calls = Arc::new(AtomicU32::new(0));
        let c2 = calls.clone();
        let s = NullOutput::new(Arc::new(SystemClock::default()))
            .open(
                req(480),
                Box::new(move |_, _| {
                    c2.fetch_add(1, Ordering::Relaxed);
                }),
            )
            .expect("open");
        let t0 = std::time::Instant::now();
        s.play().expect("play");
        std::thread::sleep(Duration::from_millis(105));
        drop(s);
        // One 10 ms period per callback, against the time that really passed: a loaded
        // machine oversleeps, and the driver catches up.
        let periods = t0.elapsed().as_secs_f64() / 0.010;
        let n = f64::from(calls.load(Ordering::Relaxed));
        assert!(
            n > 0.0 && (n - periods).abs() <= 4.0,
            "got {n} in {periods:.1} periods"
        );
    }

    #[test]
    fn rejects_empty_config() {
        let out = NullOutput::new(Arc::new(ManualClock::default()));
        assert!(out.open(req(0), Box::new(|_, _| {})).is_err());
    }
}
