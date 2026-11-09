// SPDX-License-Identifier: GPL-3.0-or-later
//! Monitoring shared by all backends: frame-clock xrun detection, latency, the event queue
//! and the no-callback watchdog.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

use crate::{DEVICE_LOST_AFTER, Event, RenderFn, Timing, XrunSource};

/// Events the error callback can queue before it starts counting drops instead.
const QUEUE_CAPACITY: usize = 64;

/// Detects underruns from the frame clock: stream time that passes without frames delivered.
///
/// Tracks `deficit = stream time elapsed - duration of frames delivered`. A healthy stream
/// keeps it bounded (bursty hosts swing by up to a few periods). The baseline is the lowest
/// deficit seen, leaking upwards by 0.1% of elapsed time so device clock drift (< 100 ppm)
/// never adds up to a false xrun. A rise above the baseline by more than the threshold is
/// one xrun, and the baseline restarts there.
#[derive(Clone, Copy, Debug)]
pub struct XrunDetector {
    rate: u32,
    threshold_ns: i64,
    origin: Option<(u64, u64)>,
    last_ns: u64,
    baseline_ns: i64,
}

impl XrunDetector {
    /// A detector for `rate` Hz and a nominal callback of `period_frames`. The threshold is
    /// three periods, at least 50 ms, which tolerates the bursty ALSA-on-PulseAudio path.
    pub fn new(rate: u32, period_frames: u32) -> Self {
        let period_ns = frames_to_ns(period_frames as u64, rate) as i64;
        Self::with_threshold(rate, (3 * period_ns).max(50_000_000))
    }

    /// A detector with an explicit threshold in nanoseconds.
    pub fn with_threshold(rate: u32, threshold_ns: i64) -> Self {
        Self {
            rate: rate.max(1),
            threshold_ns,
            origin: None,
            last_ns: 0,
            baseline_ns: 0,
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
            self.baseline_ns = 0;
            return false;
        };
        let elapsed = callback_ns.saturating_sub(t0) as i64;
        let audio = frames_to_ns(frames_before.saturating_sub(f0), self.rate) as i64;
        let deficit = elapsed - audio;
        let leak = (callback_ns.saturating_sub(self.last_ns) / 1000) as i64;
        self.last_ns = callback_ns;
        self.baseline_ns = deficit.min(self.baseline_ns + leak);
        if deficit > self.baseline_ns + self.threshold_ns {
            self.baseline_ns = deficit;
            true
        } else {
            false
        }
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
    dropped: AtomicU32,
}

impl Shared {
    /// Mark the stream playing; `now_ns` starts the watchdog grace period.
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
            .store(callback_ns, Ordering::Release);
        self.shared
            .latency_ns
            .store(t.latency_ns(), Ordering::Release);
        (self.render)(out, &t);
        self.frames += (out.len() / self.channels) as u64;
    }
}

/// Producer side of the event queue, owned by the error callback.
pub(crate) struct EventSink {
    tx: rtrb::Producer<Event>,
    shared: Arc<Shared>,
}

impl EventSink {
    /// `rt-critical`: queue an event, or count it as dropped when the queue is full.
    pub(crate) fn push(&mut self, e: Event) {
        if self.tx.push(e).is_err() {
            self.shared.dropped.fetch_add(1, Ordering::AcqRel);
        }
    }
}

/// Consumer side, owned by the stream handle.
#[derive(Debug)]
pub(crate) struct EventPoller {
    rx: rtrb::Consumer<Event>,
    shared: Arc<Shared>,
    lost_reported: bool,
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
        lost_reported: false,
    };
    (sink, poll)
}

fn merge(a: Event, b: Event) -> Option<Event> {
    match (a, b) {
        (
            Event::Xrun {
                source: s,
                count: x,
            },
            Event::Xrun {
                source: t,
                count: y,
            },
        ) if s == t => Some(Event::Xrun {
            source: s,
            count: x.saturating_add(y),
        }),
        (Event::Backend { count: x }, Event::Backend { count: y }) => Some(Event::Backend {
            count: x.saturating_add(y),
        }),
        (Event::DeviceChanged, Event::DeviceChanged) => Some(Event::DeviceChanged),
        _ => None,
    }
}

impl EventPoller {
    /// Re-arm the watchdog (after `play`).
    pub(crate) fn rearm(&mut self) {
        self.lost_reported = false;
    }

    /// Next event: queued host events first (runs of the same kind coalesced), then drops,
    /// then frame-clock xruns, then the watchdog.
    pub(crate) fn poll(&mut self, now_ns: u64) -> Option<Event> {
        if let Ok(mut ev) = self.rx.pop() {
            while let Some(m) = self.rx.peek().ok().and_then(|n| merge(ev, *n)) {
                ev = m;
                let _ = self.rx.pop();
            }
            if ev == Event::DeviceLost {
                self.lost_reported = true;
            }
            return Some(ev);
        }
        let dropped = self.shared.dropped.swap(0, Ordering::AcqRel);
        if dropped > 0 {
            return Some(Event::Backend { count: dropped });
        }
        let xruns = self.shared.frame_clock_xruns.swap(0, Ordering::AcqRel);
        if xruns > 0 {
            return Some(Event::Xrun {
                source: XrunSource::FrameClock,
                count: xruns,
            });
        }
        let last = self.shared.last_callback_ns.load(Ordering::Acquire);
        let silent = now_ns.saturating_sub(last) > DEVICE_LOST_AFTER.as_nanos() as u64;
        if self.shared.is_playing() && silent && !self.lost_reported {
            self.lost_reported = true;
            return Some(Event::DeviceLost);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MS: u64 = 1_000_000;

    /// ADR 0003 decision 5: a steady stream never trips the frame clock.
    #[test]
    fn steady_stream_has_no_xruns() {
        let mut d = XrunDetector::new(48_000, 1024);
        for i in 0..10_000u64 {
            assert!(!d.observe(i * 1024 * 1_000_000_000 / 48_000, i * 1024));
        }
    }

    /// ALSA through the PulseAudio plugin: three 682-frame callbacks back to back, then a gap.
    #[test]
    fn bursty_callbacks_are_not_xruns() {
        let mut d = XrunDetector::new(48_000, 1024);
        let burst_ns = 3 * 682 * 1_000_000_000 / 48_000;
        let (mut t, mut f) = (0u64, 0u64);
        for _ in 0..3_000 {
            for k in 0..3 {
                assert!(!d.observe(t + k * 40_000, f));
                f += 682;
            }
            t += burst_ns;
        }
    }

    /// 100 ppm device clock drift for an hour stays below the threshold.
    #[test]
    fn clock_drift_is_not_an_xrun() {
        let mut d = XrunDetector::new(48_000, 1024);
        let period = 1024.0 * 1e9 / 48_000.0 * 1.0001;
        let n = (3600.0e9 / period) as u64;
        assert!((0..n).all(|i| !d.observe((i as f64 * period) as u64, i * 1024)));
    }

    /// The silent underrun from ADR 0003 (pulse host, 35.3k of 44.1k frames/s) is caught.
    #[test]
    fn silent_underrun_is_detected() {
        let mut d = XrunDetector::new(44_100, 256);
        let period_ns = 256 * 1_000_000_000 / 35_300;
        let hits = (0..1_380u64)
            .filter(|i| d.observe(i * period_ns, i * 256))
            .count();
        assert!(hits >= 3, "got {hits} xruns in 10 s");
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

    #[test]
    fn queue_coalesces_and_counts_drops() {
        let shared = Arc::new(Shared::default());
        let (mut sink, mut poll) = event_queue(&shared);
        let xrun = Event::Xrun {
            source: XrunSource::Backend,
            count: 1,
        };
        for _ in 0..QUEUE_CAPACITY + 5 {
            sink.push(xrun);
        }
        let n = QUEUE_CAPACITY as u32;
        let coalesced = Event::Xrun {
            source: XrunSource::Backend,
            count: n,
        };
        assert_eq!(poll.poll(0), Some(coalesced));
        assert_eq!(poll.poll(0), Some(Event::Backend { count: 5 }));
        assert_eq!(poll.poll(0), None);
    }

    #[test]
    fn event_sink_and_callback_do_not_allocate() {
        let shared = Arc::new(Shared::default());
        let (mut sink, _poll) = event_queue(&shared);
        let mut cb = Callback::new(Box::new(|o, _| o.fill(0.0)), shared, 48_000, 64, 2);
        let mut buf = vec![0.0f32; 128];
        assert_no_alloc::assert_no_alloc(|| {
            for i in 0..100 {
                cb.run(&mut buf, i * MS, i * MS + 5 * MS);
                sink.push(Event::DeviceChanged);
            }
        });
    }
}
