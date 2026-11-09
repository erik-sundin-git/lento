// SPDX-License-Identifier: GPL-3.0-or-later
//! Monitoring shared by all backends: frame-clock xrun detection, latency, events and the
//! no-callback watchdog.
//!
//! Event delivery: device loss and xrun counts are sticky atomics that can never be dropped.
//! The lock-free queue only carries the remaining details (device changes, other backend
//! errors); when it is full those are counted and reported as [`Event::Backend`].
//!
//! Known limitations (review notes, M1-08c):
//! - Clocks going backwards: all time differences saturate at 0, so a backwards step in the
//!   stream clock can neither raise an xrun nor trip the watchdog; it only delays detection.
//! - Async pause/play (PipeWire): `play` restarts the frame clock at the next callback. A
//!   callback the host had already scheduled before a pause, delivered after `play`, can
//!   make the following one look late and count as a false frame-clock xrun.
//! - ALSA: the watchdog compares the last callback timestamp with `Stream::now()`. If the
//!   device's timestamps freeze (no htstamp support) while callbacks keep coming, the
//!   watchdog cannot tell, and a stream whose callbacks stop is only caught by this check.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use crate::{DEVICE_LOST_AFTER, Event, RenderFn, Timing, XrunSource};

/// Detail events the error callback can queue before it starts counting drops instead.
const QUEUE_CAPACITY: usize = 64;

/// Detects underruns from the frame clock, on every callback.
///
/// Tracks `deficit = stream time elapsed - duration of frames delivered`. Late callbacks raise
/// it, early ones lower it; on a healthy stream it stays inside a band (bursty hosts deliver
/// several callbacks at once, which only pushes it down). The reference is the top of that
/// band, which follows the deficit by at most 100 ppm of elapsed time either way, so device
/// clock drift up to 100 ppm never adds up to a false xrun while a steady shortfall (a host
/// that silently consumes fewer frames) still does. A callback whose deficit exceeds the top
/// by more than half a period, i.e. a callback 1.5 periods after the previous one on a
/// steady host, is one xrun; the top restarts there. Drift beyond 100 ppm can cause rare
/// false xruns (one per half period of accumulated excess).
#[derive(Clone, Copy, Debug)]
pub struct XrunDetector {
    rate: u32,
    threshold_ns: i64,
    origin: Option<(u64, u64)>,
    last_ns: u64,
    top_ns: i64,
}

impl XrunDetector {
    /// A detector for `rate` Hz and a nominal callback of `period_frames`; the threshold is
    /// half a period above the band.
    pub fn new(rate: u32, period_frames: u32) -> Self {
        let period_ns = frames_to_ns(period_frames as u64, rate) as i64;
        Self::with_threshold(rate, period_ns / 2)
    }

    /// A detector with an explicit threshold in nanoseconds.
    pub fn with_threshold(rate: u32, threshold_ns: i64) -> Self {
        Self {
            rate: rate.max(1),
            threshold_ns,
            origin: None,
            last_ns: 0,
            top_ns: 0,
        }
    }

    /// Forget the history, e.g. after a pause. The next observation is the new origin.
    pub fn reset(&mut self) {
        self.origin = None;
    }

    /// `rt-critical`. Feed one callback; returns `true` if an xrun happened before it.
    pub fn observe(&mut self, callback_ns: u64, frames_before: u64) -> bool {
        let Some((t0, f0)) = self.origin else {
            self.origin = Some((callback_ns, frames_before));
            self.last_ns = callback_ns;
            self.top_ns = 0;
            return false;
        };
        let elapsed = callback_ns.saturating_sub(t0) as i64;
        let audio = frames_to_ns(frames_before.saturating_sub(f0), self.rate) as i64;
        let deficit = elapsed - audio;
        let decay = (callback_ns.saturating_sub(self.last_ns) / 10_000) as i64; // 100 ppm
        self.last_ns = self.last_ns.max(callback_ns);
        let xrun = deficit > self.top_ns + self.threshold_ns;
        self.top_ns = if xrun {
            deficit
        } else {
            deficit.clamp(self.top_ns - decay, self.top_ns + decay)
        };
        xrun
    }
}

fn frames_to_ns(frames: u64, rate: u32) -> u64 {
    (frames as u128 * 1_000_000_000 / rate.max(1) as u128) as u64
}

/// State shared between the audio thread, the error callback and the stream handle.
#[derive(Debug, Default)]
pub(crate) struct Shared {
    playing: AtomicBool,
    restart_clock: AtomicBool,
    last_callback_ns: AtomicU64,
    latency_ns: AtomicU64,
    frame_clock_xruns: AtomicU32,
    backend_xruns: AtomicU32,
    device_lost: AtomicBool,
    dropped: AtomicU32,
}

impl Shared {
    /// Mark the stream playing; `now_ns` starts the watchdog grace period and re-arms it.
    pub(crate) fn on_play(&self, now_ns: u64) {
        self.last_callback_ns.store(now_ns, Ordering::Release);
        self.restart_clock.store(true, Ordering::Release);
        self.playing.store(true, Ordering::Release);
    }

    pub(crate) fn on_pause(&self) {
        self.playing.store(false, Ordering::Release);
    }

    pub(crate) fn is_playing(&self) -> bool {
        self.playing.load(Ordering::Acquire)
    }

    pub(crate) fn latency_ns(&self) -> u64 {
        self.latency_ns.load(Ordering::Acquire)
    }
}

/// Wraps the engine's render function with timing and xrun bookkeeping.
pub(crate) struct Callback {
    render: RenderFn,
    shared: Arc<Shared>,
    detector: XrunDetector,
    channels: usize,
    frames: u64,
}

impl Callback {
    pub(crate) fn new(
        render: RenderFn,
        shared: Arc<Shared>,
        rate: u32,
        period: u32,
        ch: u16,
    ) -> Self {
        Self {
            render,
            shared,
            detector: XrunDetector::new(rate, period),
            channels: ch.max(1) as usize,
            frames: 0,
        }
    }

    /// `rt-critical`: one device callback.
    pub(crate) fn run(&mut self, out: &mut [f32], callback_ns: u64, playback_ns: u64) {
        if self.shared.restart_clock.swap(false, Ordering::AcqRel) {
            self.detector.reset();
        }
        if self.detector.observe(callback_ns, self.frames) {
            self.shared.frame_clock_xruns.fetch_add(1, Ordering::AcqRel);
        }
        let t = Timing {
            frames_before: self.frames,
            callback_ns,
            playback_ns,
        };
        self.shared
            .last_callback_ns
            .fetch_max(callback_ns, Ordering::AcqRel);
        self.shared
            .latency_ns
            .store(t.latency_ns(), Ordering::Release);
        (self.render)(out, &t);
        self.frames += (out.len() / self.channels) as u64;
    }
}

/// Producer side, owned by the error callback.
pub(crate) struct EventSink {
    tx: rtrb::Producer<Event>,
    shared: Arc<Shared>,
}

impl EventSink {
    /// `rt-critical`: record an event. Loss and xruns go to sticky atomics; the rest is
    /// queued, or counted as dropped when the queue is full.
    pub(crate) fn push(&mut self, e: Event) {
        match e {
            Event::DeviceLost => self.shared.device_lost.store(true, Ordering::Release),
            Event::Xrun { count, .. } => {
                self.shared.backend_xruns.fetch_add(count, Ordering::AcqRel);
            }
            _ => {
                if self.tx.push(e).is_err() {
                    self.shared.dropped.fetch_add(1, Ordering::AcqRel);
                }
            }
        }
    }
}

/// Consumer side, owned by the stream handle.
#[derive(Debug)]
pub(crate) struct EventPoller {
    rx: rtrb::Consumer<Event>,
    shared: Arc<Shared>,
    /// `last_callback_ns` when loss was last reported. The watchdog re-arms as soon as it
    /// changes: a callback arrived, or `play` restarted the grace period.
    lost_at: Option<u64>,
}

/// Build the queue pair for one stream.
pub(crate) fn event_queue(shared: &Arc<Shared>) -> (EventSink, EventPoller) {
    let (tx, rx) = rtrb::RingBuffer::new(QUEUE_CAPACITY);
    let sink = EventSink {
        tx,
        shared: shared.clone(),
    };
    let poll = EventPoller {
        rx,
        shared: shared.clone(),
        lost_at: None,
    };
    (sink, poll)
}

fn merge(a: Event, b: Event) -> Option<Event> {
    match (a, b) {
        (Event::Backend { count: x }, Event::Backend { count: y }) => Some(Event::Backend {
            count: x.saturating_add(y),
        }),
        (Event::DeviceChanged, Event::DeviceChanged) => Some(Event::DeviceChanged),
        _ => None,
    }
}

impl EventPoller {
    /// Next event: device loss, then xruns (host, frame clock), then queued details (runs of
    /// the same kind coalesced), then drops.
    pub(crate) fn poll(&mut self, now_ns: u64) -> Option<Event> {
        let last = self.shared.last_callback_ns.load(Ordering::Acquire);
        if self.lost_at.is_some_and(|at| at != last) {
            self.lost_at = None;
        }
        let silent = now_ns.saturating_sub(last) > DEVICE_LOST_AFTER.as_nanos() as u64;
        let watchdog = self.shared.is_playing() && silent && self.lost_at.is_none();
        if self.shared.device_lost.swap(false, Ordering::AcqRel) || watchdog {
            self.lost_at = Some(last);
            return Some(Event::DeviceLost);
        }
        for (counter, source) in [
            (&self.shared.backend_xruns, XrunSource::Backend),
            (&self.shared.frame_clock_xruns, XrunSource::FrameClock),
        ] {
            let count = counter.swap(0, Ordering::AcqRel);
            if count > 0 {
                return Some(Event::Xrun { source, count });
            }
        }
        if let Ok(mut ev) = self.rx.pop() {
            while let Some(m) = self.rx.peek().ok().and_then(|n| merge(ev, *n)) {
                ev = m;
                let _ = self.rx.pop();
            }
            return Some(ev);
        }
        let dropped = self.shared.dropped.swap(0, Ordering::AcqRel);
        (dropped > 0).then_some(Event::Backend { count: dropped })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;
    const PERIOD_NS: f64 = 1024.0 * 1e9 / 48_000.0;

    /// Feed `n` steady 1024-frame callbacks with the given drift; returns the xrun indices.
    fn run(d: &mut XrunDetector, n: u64, drift: f64, drop_every: u64) -> Vec<u64> {
        let (mut t, mut hits) = (0.0, vec![]);
        for i in 0..n {
            if drop_every > 0 && i > 0 && i % drop_every == 0 {
                t += PERIOD_NS * (1.0 + drift); // one callback the device played without us
            }
            if d.observe(t as u64, i * 1024) {
                hits.push(i);
            }
            t += PERIOD_NS * (1.0 + drift);
        }
        hits
    }

    /// ADR 0003 decision 5: a steady stream never trips the frame clock.
    #[test]
    fn steady_stream_has_no_xruns() {
        assert_eq!(
            run(&mut XrunDetector::new(48_000, 1024), 10_000, 0.0, 0),
            [0u64; 0]
        );
    }

    /// ±100 ppm device clock drift for an hour is not an xrun.
    #[test]
    fn clock_drift_is_not_an_xrun() {
        let n = (3600.0e9 / PERIOD_NS) as u64;
        for drift in [1e-4, -1e-4] {
            let hits = run(&mut XrunDetector::new(48_000, 1024), n, drift, 0);
            assert_eq!(hits, [0u64; 0], "drift {drift}");
        }
    }

    /// Review #5: one dropped period (21 ms) every 25 s is reported every time, also
    /// under 100 ppm drift either way.
    #[test]
    fn single_period_drops_at_long_intervals_are_detected() {
        let every = (25.0e9 / PERIOD_NS) as u64;
        let n = every * 20 + 1;
        for drift in [0.0, 1e-4, -1e-4] {
            let hits = run(&mut XrunDetector::new(48_000, 1024), n, drift, every);
            let want: Vec<u64> = (1..=20).map(|k| k * every).collect();
            assert_eq!(hits, want, "drift {drift}");
        }
    }

    /// ALSA through the PulseAudio plugin: three 682-frame callbacks back to back, then a gap.
    /// The bursts are not xruns, but one burst arriving a callback late is.
    #[test]
    fn bursty_callbacks_are_not_xruns_but_late_bursts_are() {
        let mut d = XrunDetector::new(48_000, 1024);
        let cb_ns = 682 * 1_000_000_000 / 48_000;
        let (mut t, mut f, mut hits) = (0u64, 0u64, vec![]);
        for b in 0..3_000u64 {
            if b == 2_000 {
                t += cb_ns;
            }
            for k in 0..3 {
                if d.observe(t + k * 40_000, f) {
                    hits.push(b);
                }
                f += 682;
            }
            t += 3 * cb_ns;
        }
        assert_eq!(hits, [2_000]);
    }

    /// The silent underrun from ADR 0003 (pulse host, 35.3k of 44.1k frames/s) is caught.
    #[test]
    fn silent_underrun_is_detected() {
        let mut d = XrunDetector::new(44_100, 256);
        let period_ns = 256 * 1_000_000_000 / 35_300;
        let hits = (0..1_380u64)
            .filter(|i| d.observe(i * period_ns, i * 256))
            .count();
        assert!(hits >= 10, "got {hits} xruns in 10 s");
    }

    #[test]
    fn one_gap_is_one_xrun_and_reset_forgets() {
        let mut d = XrunDetector::new(48_000, 480);
        assert!(!d.observe(0, 0));
        assert!(!d.observe(10 * MS, 480));
        assert!(d.observe(100 * MS, 960), "80 ms without frames");
        assert!(!d.observe(110 * MS, 1440));
        d.reset();
        assert!(!d.observe(10_000 * MS, 1920), "a pause is not an xrun");
    }

    /// Review #2: loss and xruns survive a full queue; details are coalesced or counted.
    #[test]
    fn loss_and_xruns_cannot_be_dropped() {
        let shared = Arc::new(Shared::default());
        let (mut sink, mut poll) = event_queue(&shared);
        for _ in 0..QUEUE_CAPACITY + 5 {
            sink.push(Event::Backend { count: 1 });
        }
        sink.push(Event::DeviceChanged);
        sink.push(Event::DeviceLost);
        for _ in 0..3 {
            sink.push(Event::Xrun {
                source: XrunSource::Backend,
                count: 1,
            });
        }
        assert_eq!(poll.poll(0), Some(Event::DeviceLost));
        let xruns = Event::Xrun {
            source: XrunSource::Backend,
            count: 3,
        };
        assert_eq!(poll.poll(0), Some(xruns));
        let n = QUEUE_CAPACITY as u32;
        assert_eq!(poll.poll(0), Some(Event::Backend { count: n }));
        assert_eq!(
            poll.poll(0),
            Some(Event::Backend { count: 6 }),
            "5 + DeviceChanged"
        );
        assert_eq!(poll.poll(0), None);
    }

    /// Review #9: the callback, including its xrun path, and the error sink are allocation
    /// free.
    // TODO(M1-02): switch to testkit::rt
    #[test]
    #[ignore = "allocation check moves to testkit::rt (M1-02)"]
    fn event_sink_and_callback_do_not_allocate() {
        let shared = Arc::new(Shared::default());
        let (mut sink, _poll) = event_queue(&shared);
        let mut cb = Callback::new(Box::new(|o, _| o.fill(0.0)), shared, 48_000, 64, 2);
        let mut buf = vec![0.0f32; 128];
        crate::alloc_check::assert_no_alloc(|| {
            for i in 0..100 {
                let t = if i % 10 == 0 { i * 10 * MS } else { i * MS }; // late: xruns
                cb.run(&mut buf, t, t + 5 * MS);
                sink.push(Event::DeviceChanged);
                sink.push(Event::DeviceLost);
                sink.push(Event::Xrun {
                    source: XrunSource::Backend,
                    count: 1,
                });
            }
        });
        assert!(cb.shared.frame_clock_xruns.load(Ordering::Acquire) > 0);
    }
}
