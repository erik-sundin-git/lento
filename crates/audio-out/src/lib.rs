// SPDX-License-Identifier: GPL-3.0-or-later
//! Audio output behind the [`AudioOutput`] trait (ADR 0003).
//!
//! - [`CpalOutput`] plays through cpal. On Linux it tries the PipeWire, PulseAudio and ALSA
//!   hosts in that order, always with a fixed buffer ([`DEFAULT_BUFFER_FRAMES`]).
//! - [`NullOutput`] is the headless backend for tests. Driven by a [`ManualClock`] it is
//!   fully deterministic.
//!
//! Both backends share the same monitoring: latency comes from the callback timestamps, xruns
//! are detected from the frame clock as well as reported by the host, and a stream that stops
//! calling back for [`DEVICE_LOST_AFTER`] while playing is reported as [`Event::DeviceLost`].
//! The host's error callback only pushes into a lock-free queue; [`OutputStream::poll_event`]
//! drains it on a normal thread.

mod cpal_backend;
mod monitor;
mod null;

use std::time::Duration;

pub use cpal_backend::{CpalOutput, CpalStream, HostKind};
pub use monitor::XrunDetector;
pub use null::{Clock, ManualClock, NullOutput, NullStream, SystemClock};

/// Frames per callback we always request: 21.3 ms at 48 kHz. Never use the host default
/// (cpal's PulseAudio host then buffers about 2 s).
pub const DEFAULT_BUFFER_FRAMES: u32 = 1024;

/// A stream that is playing but has not called back for this long counts as lost.
pub const DEVICE_LOST_AFTER: Duration = Duration::from_millis(500);

/// What the engine asks for. The backend may round; [`OutputStream::config`] says what it got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputRequest {
    /// `None` uses the device's preferred rate (the PipeWire graph rate). Never assume the file's.
    pub sample_rate: Option<u32>,
    /// Interleaved channels per frame.
    pub channels: u16,
    /// Frames per callback, always requested as a fixed size.
    pub buffer_frames: u32,
}

impl Default for OutputRequest {
    fn default() -> Self {
        Self {
            sample_rate: None,
            channels: 2,
            buffer_frames: DEFAULT_BUFFER_FRAMES,
        }
    }
}

/// What the stream actually runs at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OutputConfig {
    /// Device sample rate in Hz.
    pub sample_rate: u32,
    /// Interleaved channels per frame.
    pub channels: u16,
    /// Nominal frames per callback. Treat it as a hint: callbacks may be shorter or longer
    /// (ALSA through the PulseAudio plugin gives 2/3 of it, the PulseAudio host up to 2x).
    pub buffer_frames: u32,
}

/// Per-callback timing, all on the stream clock (nanoseconds since an arbitrary origin).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Timing {
    /// Frames handed to the device before this callback, since the stream was opened.
    pub frames_before: u64,
    /// When the callback was invoked.
    pub callback_ns: u64,
    /// Predicted instant the first frame of this buffer reaches the DAC.
    pub playback_ns: u64,
}

impl Timing {
    /// Output latency of this buffer's first frame. Read it on every callback: it changes when
    /// the route changes (23 ms to 71 ms when a stream moved to Bluetooth in ADR 0003).
    pub fn latency_ns(&self) -> u64 {
        self.playback_ns.saturating_sub(self.callback_ns)
    }
}

/// Who noticed an xrun.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XrunSource {
    /// The host reported it (cpal `ErrorKind::Xrun`).
    Backend,
    /// Our frame-clock check: stream time ran ahead of the frames we delivered.
    FrameClock,
}

/// Non-sample events from a stream, returned by [`OutputStream::poll_event`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Event {
    /// One or more underruns, coalesced.
    Xrun {
        /// Who noticed them.
        source: XrunSource,
        /// How many, at least 1.
        count: u32,
    },
    /// The stream moved to another device and keeps running. Re-read latency.
    DeviceChanged,
    /// The device is gone or stopped calling back: rebuild on the default device, pause, notify.
    DeviceLost,
    /// Other host errors, coalesced. Also counts events dropped because the queue was full.
    Backend {
        /// How many, at least 1.
        count: u32,
    },
}

/// Errors from opening or controlling a stream.
#[derive(Debug, thiserror::Error)]
pub enum OutputError {
    /// No host offered a usable output device.
    #[error("no audio output device available")]
    NoDevice,
    /// The device cannot run the requested configuration.
    #[error("unsupported output configuration: {0}")]
    UnsupportedConfig(String),
    /// The backend failed.
    #[error("audio backend error: {0}")]
    Backend(String),
    /// No output device has this name.
    #[error("{}", unknown_device(name, available))]
    UnknownDevice {
        /// The name asked for.
        name: String,
        /// The names that exist (device ids), default first where known.
        available: Vec<String>,
    },
    /// The name is the description of several devices; name one by its id.
    #[error("audio output device name {name:?} is ambiguous; use one of: {}", matches.join(", "))]
    AmbiguousDevice {
        /// The name asked for.
        name: String,
        /// The ids of the devices with that description.
        matches: Vec<String>,
    },
}

fn unknown_device(name: &str, available: &[String]) -> String {
    match available {
        [] => format!("no audio output device named {name:?}"),
        _ => format!(
            "no audio output device named {name:?}; available: {}",
            available.join(", ")
        ),
    }
}

/// `rt-critical`: called on the audio thread. Fill `out` (interleaved f32) completely.
/// No allocation, locks, syscalls, logging or panics.
pub type RenderFn = Box<dyn FnMut(&mut [f32], &Timing) + Send + 'static>;

/// A running output stream. Streams start paused.
pub trait OutputStream: Send {
    /// The configuration the stream runs at.
    fn config(&self) -> OutputConfig;
    /// Start (or resume) calling the render function.
    fn play(&self) -> Result<(), OutputError>;
    /// Stop calling the render function.
    fn pause(&self) -> Result<(), OutputError>;
    /// Current instant on the stream clock, comparable with the [`Timing`] fields.
    fn now_ns(&self) -> u64;
    /// Output latency reported by the most recent callback (0 before the first one).
    fn latency_ns(&self) -> u64;
    /// Next pending event, if any. Call it regularly from a non-real-time thread: it also runs
    /// the [`DEVICE_LOST_AFTER`] watchdog.
    fn poll_event(&mut self) -> Option<Event>;
}

/// A source of output streams.
pub trait AudioOutput {
    /// The stream type this backend opens.
    type Stream: OutputStream;
    /// Open a paused stream that calls `render` once it plays.
    fn open(&self, req: OutputRequest, render: RenderFn) -> Result<Self::Stream, OutputError>;

    /// Make later [`AudioOutput::open`]s use the device called `name`, or the default device
    /// with `None`, after checking that it exists now: [`OutputError::NoDevice`] if there is
    /// no default device, [`OutputError::UnknownDevice`] if none has that name.
    ///
    /// Provided for backends with one device: `None` succeeds, any name is unknown.
    fn select_device(&mut self, name: Option<&str>) -> Result<(), OutputError> {
        match name {
            None => Ok(()),
            Some(n) => Err(OutputError::UnknownDevice {
                name: n.to_owned(),
                available: Vec::new(),
            }),
        }
    }
}
