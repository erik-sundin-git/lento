// SPDX-License-Identifier: GPL-3.0-or-later
//! cpal backend: native PipeWire, then PulseAudio, then ALSA on Linux (ADR 0003).

use std::sync::Arc;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, ErrorKind, HostId, OutputCallbackInfo, SampleFormat, StreamConfig};

use crate::monitor::{Callback, EventPoller, EventSink, Shared, event_queue};
use crate::{
    AudioOutput, Event, OutputConfig, OutputError, OutputRequest, OutputStream, RenderFn,
    XrunSource,
};

/// The cpal hosts we know how to use, in our order of preference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostKind {
    /// cpal's native PipeWire host (feature `pipewire`).
    PipeWire,
    /// cpal's native PulseAudio host (feature `pulseaudio`), always with a fixed buffer.
    PulseAudio,
    /// ALSA, which also reaches PipeWire or PulseAudio through their ALSA plugins.
    Alsa,
}

impl HostKind {
    /// The cpal host for this kind, if it is compiled in.
    fn id(self) -> Option<HostId> {
        match self {
            #[cfg(all(target_os = "linux", feature = "pipewire"))]
            HostKind::PipeWire => Some(HostId::PipeWire),
            #[cfg(all(target_os = "linux", feature = "pulseaudio"))]
            HostKind::PulseAudio => Some(HostId::PulseAudio),
            #[cfg(target_os = "linux")]
            HostKind::Alsa => Some(HostId::Alsa),
            #[allow(unreachable_patterns)]
            _ => None,
        }
    }
}

/// Real output through cpal. Opens the *default* device and lets the sound server route it.
#[derive(Clone, Debug)]
pub struct CpalOutput {
    hosts: Vec<HostKind>,
}

impl Default for CpalOutput {
    /// PipeWire, then PulseAudio, then ALSA. Hosts that are not compiled in are skipped.
    fn default() -> Self {
        Self::with_hosts(vec![
            HostKind::PipeWire,
            HostKind::PulseAudio,
            HostKind::Alsa,
        ])
    }
}

impl CpalOutput {
    /// Try exactly these hosts, in this order.
    pub fn with_hosts(hosts: Vec<HostKind>) -> Self {
        Self { hosts }
    }

    /// Pick the first host with a default device that can run `req` as interleaved f32.
    fn select(
        &self,
        req: &OutputRequest,
    ) -> Result<(HostKind, cpal::Device, StreamConfig), OutputError> {
        let available = cpal::available_hosts();
        let mut last = OutputError::NoDevice;
        for &kind in &self.hosts {
            let Some(id) = kind.id().filter(|id| available.contains(id)) else {
                continue;
            };
            let Ok(host) = cpal::host_from_id(id) else {
                continue;
            };
            let Some(dev) = host.default_output_device() else {
                continue;
            };
            match stream_config(&dev, req) {
                Ok(cfg) => return Ok((kind, dev, cfg)),
                Err(e) => last = e,
            }
        }
        Err(last)
    }
}

fn backend(e: cpal::Error) -> OutputError {
    OutputError::Backend(e.to_string())
}

/// The device's rate unless the request names one, f32, and always a fixed buffer, clamped
/// into the device's range.
fn stream_config(dev: &cpal::Device, req: &OutputRequest) -> Result<StreamConfig, OutputError> {
    let rate = match req.sample_rate {
        Some(r) => r,
        None => dev.default_output_config().map_err(backend)?.sample_rate(),
    };
    let range = dev
        .supported_output_configs()
        .map_err(backend)?
        .find(|r| {
            r.sample_format() == SampleFormat::F32
                && r.channels() == req.channels
                && (r.min_sample_rate()..=r.max_sample_rate()).contains(&rate)
        })
        .ok_or_else(|| OutputError::UnsupportedConfig(format!("{req:?} as f32 at {rate} Hz")))?;
    let frames = match *range.buffer_size() {
        cpal::SupportedBufferSize::Range { min, max } => req.buffer_frames.clamp(min, max),
        cpal::SupportedBufferSize::Unknown => req.buffer_frames,
    };
    Ok(StreamConfig {
        channels: req.channels,
        sample_rate: rate,
        buffer_size: BufferSize::Fixed(frames),
    })
}

/// Map a cpal error to our event (ADR 0003 decision 6).
fn classify(kind: ErrorKind) -> Event {
    match kind {
        ErrorKind::Xrun => Event::Xrun {
            source: XrunSource::Backend,
            count: 1,
        },
        ErrorKind::DeviceChanged => Event::DeviceChanged,
        ErrorKind::DeviceNotAvailable | ErrorKind::StreamInvalidated => Event::DeviceLost,
        _ => Event::Backend { count: 1 },
    }
}

/// A running cpal stream.
pub struct CpalStream {
    stream: cpal::Stream,
    host: HostKind,
    cfg: OutputConfig,
    shared: Arc<Shared>,
    poller: EventPoller,
}

impl std::fmt::Debug for CpalStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CpalStream")
            .field("host", &self.host)
            .field("cfg", &self.cfg)
            .finish_non_exhaustive()
    }
}

impl CpalStream {
    /// The host the stream was opened on.
    pub fn host(&self) -> HostKind {
        self.host
    }
}

impl OutputStream for CpalStream {
    fn config(&self) -> OutputConfig {
        self.cfg
    }
    fn play(&self) -> Result<(), OutputError> {
        self.shared.on_play(self.now_ns());
        self.stream.play().map_err(|e| {
            self.shared.on_pause();
            backend(e)
        })
    }
    fn pause(&self) -> Result<(), OutputError> {
        self.shared.on_pause();
        self.stream.pause().map_err(backend)
    }
    fn now_ns(&self) -> u64 {
        self.stream.now().as_nanos() as u64
    }
    fn latency_ns(&self) -> u64 {
        self.shared.latency_ns()
    }
    fn poll_event(&mut self) -> Option<Event> {
        let ev = self.poller.poll(self.now_ns());
        if !self.shared.is_playing() {
            self.poller.rearm();
        }
        ev
    }
}

impl AudioOutput for CpalOutput {
    type Stream = CpalStream;

    /// Hosts are tried in order until one has a default device that supports the request.
    /// Building the stream itself is not retried on another host.
    fn open(&self, req: OutputRequest, render: RenderFn) -> Result<CpalStream, OutputError> {
        let (host, dev, sc) = self.select(&req)?;
        let BufferSize::Fixed(frames) = sc.buffer_size else {
            return Err(OutputError::UnsupportedConfig("no fixed buffer".into()));
        };
        let shared = Arc::new(Shared::default());
        let (mut sink, poller): (EventSink, EventPoller) = event_queue(&shared);
        let mut cb = Callback::new(render, shared.clone(), sc.sample_rate, frames, sc.channels);
        // `rt-critical`.
        let data = move |out: &mut [f32], info: &OutputCallbackInfo| {
            let ts = info.timestamp();
            cb.run(
                out,
                ts.callback.as_nanos() as u64,
                ts.playback.as_nanos() as u64,
            );
        };
        // `rt-critical`: may run on the audio thread, so it only queues.
        let error = move |e: cpal::Error| sink.push(classify(e.kind()));
        let stream = dev
            .build_output_stream::<f32, _, _>(sc, data, error, None)
            .map_err(backend)?;
        let cfg = OutputConfig {
            sample_rate: sc.sample_rate,
            channels: sc.channels,
            buffer_frames: stream.buffer_size().unwrap_or(frames),
        };
        Ok(CpalStream {
            stream,
            host,
            cfg,
            shared,
            poller,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;

    #[test]
    fn errors_map_to_events() {
        assert_eq!(classify(ErrorKind::DeviceChanged), Event::DeviceChanged);
        assert_eq!(classify(ErrorKind::DeviceNotAvailable), Event::DeviceLost);
        assert_eq!(classify(ErrorKind::StreamInvalidated), Event::DeviceLost);
        assert_eq!(
            classify(ErrorKind::BackendError),
            Event::Backend { count: 1 }
        );
        let xrun = Event::Xrun {
            source: XrunSource::Backend,
            count: 1,
        };
        assert_eq!(classify(ErrorKind::Xrun), xrun);
    }

    #[test]
    fn default_host_order() {
        let order = CpalOutput::default().hosts;
        assert_eq!(
            order,
            [HostKind::PipeWire, HostKind::PulseAudio, HostKind::Alsa]
        );
    }

    /// Real device, SILENCE only. Opens the default device and never changes the default sink.
    #[test]
    #[ignore = "needs a sound device; plays 300 ms of silence"]
    fn real_device_plays_silence() {
        let calls = Arc::new(AtomicU32::new(0));
        let c2 = calls.clone();
        let mut s = CpalOutput::default()
            .open(
                OutputRequest::default(),
                Box::new(move |out, _| {
                    out.fill(0.0);
                    c2.fetch_add(1, Ordering::Relaxed);
                }),
            )
            .expect("open default output");
        s.play().expect("play");
        std::thread::sleep(Duration::from_millis(300));
        s.pause().expect("pause");
        eprintln!(
            "host {:?}, {:?}, latency {:.1} ms, events {:?}",
            s.host(),
            s.config(),
            s.latency_ns() as f64 / 1e6,
            std::iter::from_fn(|| s.poll_event()).collect::<Vec<_>>()
        );
        assert!(calls.load(Ordering::Relaxed) > 0);
        assert!(s.latency_ns() > 0);
    }
}
