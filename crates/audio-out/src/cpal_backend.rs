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

/// Real output through cpal. Opens the *default* device and lets the sound server route it,
/// unless [`AudioOutput::select_device`] named one.
#[derive(Clone, Debug)]
pub struct CpalOutput {
    hosts: Vec<HostKind>,
    device: Option<Named>,
}

/// A device chosen by name in [`AudioOutput::select_device`].
#[derive(Clone, Debug)]
struct Named {
    name: String,
    host: HostKind,
    id: cpal::DeviceId,
    /// Every device id seen when it was selected, for the error if it disappears.
    available: Vec<String>,
}

impl Named {
    fn unknown(&self) -> OutputError {
        OutputError::UnknownDevice {
            name: self.name.clone(),
            available: self.available.clone(),
        }
    }
}

/// The index of the device called `name`: its id first, else a description name (`desc(i)`,
/// asked only when no id matches). Descriptions are matched host by host (`hosts[i]`, listed
/// in host order): the first host with any match decides, so the same sink seen under both
/// PipeWire and PulseAudio is not ambiguous, but two matches on one host are. Exact and
/// case-sensitive.
fn pick<K: PartialEq>(
    name: &str,
    ids: &[String],
    hosts: &[K],
    mut desc: impl FnMut(usize) -> Option<String>,
) -> Result<usize, OutputError> {
    if let Some(i) = ids.iter().position(|id| id == name) {
        return Ok(i);
    }
    let all: Vec<usize> = (0..ids.len())
        .filter(|&i| desc(i).is_some_and(|d| d == name))
        .collect();
    let found: Vec<usize> = match all.first() {
        Some(&f) => all.into_iter().filter(|&i| hosts[i] == hosts[f]).collect(),
        None => all,
    };
    match found[..] {
        [i] => Ok(i),
        [] => Err(OutputError::UnknownDevice {
            name: name.to_owned(),
            available: ids.to_vec(),
        }),
        _ => Err(OutputError::AmbiguousDevice {
            name: name.to_owned(),
            matches: found.iter().map(|&i| ids[i].clone()).collect(),
        }),
    }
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
        Self {
            hosts,
            device: None,
        }
    }

    /// Our hosts that are compiled in and start, in order.
    fn hosts(&self) -> impl Iterator<Item = (HostKind, cpal::Host)> + '_ {
        let available = cpal::available_hosts();
        self.hosts.iter().filter_map(move |&kind| {
            let id = kind.id().filter(|id| available.contains(id))?;
            Some((kind, cpal::host_from_id(id).ok()?))
        })
    }

    /// The named device if one was selected (on its own host only), else the first host with
    /// a default device that can run `req` as interleaved f32.
    fn select(
        &self,
        req: &OutputRequest,
    ) -> Result<(HostKind, cpal::Device, StreamConfig), OutputError> {
        if let Some(n) = &self.device {
            let dev = self
                .hosts()
                .find(|(kind, _)| *kind == n.host)
                .and_then(|(_, h)| h.device_by_id(&n.id))
                .ok_or_else(|| n.unknown())?;
            let cfg = stream_config(&dev, req)?;
            return Ok((n.host, dev, cfg));
        }
        let mut last = OutputError::NoDevice;
        for (kind, host) in self.hosts() {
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

/// The closure cpal calls for samples. `rt-critical`.
fn data_callback(mut cb: Callback) -> impl FnMut(&mut [f32], &OutputCallbackInfo) + Send {
    move |out, info| {
        let ts = info.timestamp();
        cb.run(
            out,
            ts.callback.as_nanos() as u64,
            ts.playback.as_nanos() as u64,
        );
    }
}

/// The closure cpal calls on errors. `rt-critical`: it may run on the audio thread, so it
/// only records the event.
fn error_callback(mut sink: EventSink) -> impl FnMut(cpal::Error) + Send {
    move |e| sink.push(classify(e.kind()))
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
        self.poller.poll(self.now_ns())
    }
}

impl AudioOutput for CpalOutput {
    type Stream = CpalStream;

    /// A name matches a device's id (`alsa:default`) exactly, or else exactly one device's
    /// description name (case-sensitive). Devices are listed once, here; later opens look the
    /// matched id up again on its host.
    fn select_device(&mut self, name: Option<&str>) -> Result<(), OutputError> {
        let Some(name) = name else {
            if !self
                .hosts()
                .any(|(_, h)| h.default_output_device().is_some())
            {
                return Err(OutputError::NoDevice);
            }
            self.device = None;
            return Ok(());
        };
        let mut devices = Vec::new();
        for (kind, host) in self.hosts() {
            let Ok(list) = host.output_devices() else {
                continue;
            };
            devices.extend(list.filter_map(|d| Some((kind, d.id().ok()?, d))));
        }
        let available: Vec<String> = devices.iter().map(|(_, id, _)| id.to_string()).collect();
        let hosts: Vec<HostKind> = devices.iter().map(|(k, _, _)| *k).collect();
        let i = pick(name, &available, &hosts, |i| {
            let d = devices[i].2.description().ok()?;
            Some(d.name().to_owned())
        })?;
        let (host, id, _) = devices.swap_remove(i);
        self.device = Some(Named {
            name: name.to_owned(),
            host,
            id,
            available,
        });
        Ok(())
    }

    /// Hosts are tried in order until one has the selected device and it supports the request.
    /// Building the stream itself is not retried on another host.
    fn open(&self, req: OutputRequest, render: RenderFn) -> Result<CpalStream, OutputError> {
        let (host, dev, sc) = self.select(&req)?;
        let BufferSize::Fixed(frames) = sc.buffer_size else {
            return Err(OutputError::UnsupportedConfig("no fixed buffer".into()));
        };
        let shared = Arc::new(Shared::default());
        let (sink, poller): (EventSink, EventPoller) = event_queue(&shared);
        let cb = Callback::new(render, shared.clone(), sc.sample_rate, frames, sc.channels);
        let (data, error) = (data_callback(cb), error_callback(sink));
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

    /// Review round 1: ids match first, then exactly one description; never a substring.
    #[test]
    fn pick_matches_id_then_a_unique_description() {
        let ids: Vec<String> = ["alsa:a", "alsa:b", "alsa:c"].map(String::from).into();
        let hosts = [0, 0, 0];
        let descs = ["Speakers", "USB", "USB"];
        let desc = |i: usize| Some(descs[i].to_owned());
        assert_eq!(pick("alsa:b", &ids, &hosts, desc).ok(), Some(1));
        assert_eq!(pick("Speakers", &ids, &hosts, desc).ok(), Some(0));
        // An id wins over a description equal to it, and descriptions are not asked.
        let named_like_id = |_: usize| -> Option<String> { panic!("description asked") };
        assert_eq!(pick("alsa:c", &ids, &hosts, named_like_id).ok(), Some(2));
        match pick("USB", &ids, &hosts, desc) {
            Err(OutputError::AmbiguousDevice { name, matches }) => {
                assert_eq!(name, "USB");
                assert_eq!(matches, ["alsa:b", "alsa:c"]);
            }
            other => panic!("expected AmbiguousDevice, got {other:?}"),
        }
        for missing in ["speakers", "Speak", "alsa:"] {
            match pick(missing, &ids, &hosts, desc) {
                Err(OutputError::UnknownDevice { name, available }) => {
                    assert_eq!(name, missing);
                    assert_eq!(available, ids);
                }
                other => panic!("expected UnknownDevice for {missing}, got {other:?}"),
            }
        }
        // A device without a description can still be named by its id only.
        assert!(pick("Speakers", &ids, &hosts, |_| None).is_err());
        // The same sink under two hosts: the first host in order wins, not ambiguous.
        let ids: Vec<String> = ["pw:1", "pw:2", "pulse:1"].map(String::from).into();
        let descs = ["Built-in", "USB", "Built-in"];
        let d = |i: usize| Some(descs[i].to_owned());
        assert_eq!(pick("Built-in", &ids, &[0, 0, 1], d).ok(), Some(0));
        // A host with no match is skipped; two matches on the deciding host are ambiguous.
        assert_eq!(pick("USB", &ids, &[0, 1, 1], d).ok(), Some(1));
        let r = pick("Built-in", &ids, &[0, 1, 0], d);
        assert!(
            matches!(r, Err(OutputError::AmbiguousDevice { .. })),
            "{r:?}"
        );
    }

    /// Review #9: the cpal closures, including the xrun path, do not allocate.
    #[test]
    fn cpal_closures_do_not_allocate() {
        use cpal::{OutputStreamTimestamp, StreamInstant};
        let shared = Arc::new(Shared::default());
        let (sink, mut poll) = event_queue(&shared);
        let cb = Callback::new(Box::new(|o, _| o.fill(0.0)), shared, 48_000, 64, 2);
        let (mut data, mut error) = (data_callback(cb), error_callback(sink));
        let mut buf = vec![0.0f32; 128];
        let mut errors: Vec<cpal::Error> = [ErrorKind::Xrun, ErrorKind::DeviceChanged]
            .iter()
            .cycle()
            .take(100)
            .map(|&k| cpal::Error::new(k))
            .collect();
        slowdown_testkit::rt::assert_no_alloc(|| {
            for (i, e) in (0..100u64).zip(errors.drain(..)) {
                let t = if i % 10 == 0 { i * 10 } else { i } * 1_000_000; // late: xruns
                let ts = OutputStreamTimestamp {
                    callback: StreamInstant::from_nanos(t),
                    playback: StreamInstant::from_nanos(t + 5_000_000),
                };
                data(&mut buf, &OutputCallbackInfo::new(ts));
                error(e);
            }
        });
        let events: Vec<Event> = std::iter::from_fn(|| poll.poll(0)).collect();
        assert!(events.contains(&Event::DeviceChanged), "{events:?}");
        assert!(events.iter().any(|e| matches!(
            e,
            Event::Xrun {
                source: XrunSource::FrameClock,
                ..
            }
        )));
    }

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
