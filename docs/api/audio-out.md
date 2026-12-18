# lento-audio-out
Audio output behind the `AudioOutput`/`OutputStream` traits (ADR 0003): cpal backend and a deterministic headless null backend, sharing latency/xrun/device-loss monitoring. Package `lento-audio-out`.

## Summary
Audio output behind the `AudioOutput` / `OutputStream` traits (ADR 0003): a cpal backend and a headless null backend.
- `AudioOutput::open(OutputRequest, RenderFn) -> Stream`; `select_device(Option<&str>)` pins a device by id or description.
- `OutputStream`: `play()`, `pause()`, `config()`, `now_ns()`, `latency_ns()`, `poll_event() -> Option<Event>`.
- `RenderFn = Box<dyn FnMut(&mut [f32], &Timing) + Send>` fills interleaved f32; it runs on the audio thread.
- `CpalOutput::default()` / `with_hosts(vec![HostKind..])` is the real backend; `NullOutput::new(clock)` with `ManualClock` / `SystemClock` is for tests.
- `Event`: `Xrun`, `DeviceChanged`, `DeviceLost`, `Backend`. `OutputError`: `NoDevice`, `UnsupportedConfig`, `Backend`, `UnknownDevice`, `AmbiguousDevice`.
- Real-time: `RenderFn` is `rt-critical` (fill `out` completely; no alloc, locks, syscalls, logging or panics).
- Streams start paused: call `play()`. Dropping a stream stops its callbacks.
- Call `poll_event` regularly from a non-real-time thread; it also runs the 500 ms device-lost watchdog. On `DeviceLost` rebuild on the default device; on `DeviceChanged` re-read latency.
- Use the rate from `OutputStream::config()` (`sample_rate: None` = device rate); resampling is the caller's job. `buffer_frames` is only a hint.
- A named device that has vanished fails `open` with `UnknownDevice` (no fallback to the default).
- Tests: with `ManualClock`, time moves only via `advance_and_settle`; plain `advance` does not wait.
- Depends on: cpal (PipeWire, PulseAudio, ALSA). Used by: `lento-engine` (`AudioPlayback`); frontends do not use it directly.

## Public API (crate root)
```rust
pub const DEFAULT_BUFFER_FRAMES: u32 = 1024;  pub const DEVICE_LOST_AFTER: Duration = 500 ms;
pub struct OutputRequest { pub sample_rate: Option<u32>, pub channels: u16, pub buffer_frames: u32 }  // Default: None, 2, 1024
pub struct OutputConfig  { pub sample_rate: u32, pub channels: u16, pub buffer_frames: u32 }
pub struct Timing { pub frames_before: u64, pub callback_ns: u64, pub playback_ns: u64 }  // Timing::latency_ns(&self) -> u64
pub enum XrunSource { Backend, FrameClock }
#[non_exhaustive] pub enum Event { Xrun{source: XrunSource, count: u32}, DeviceChanged, DeviceLost, Backend{count: u32} }
pub enum OutputError { NoDevice, UnsupportedConfig(String), Backend(String), UnknownDevice{name: String, available: Vec<String>}, AmbiguousDevice{name: String, matches: Vec<String>} }
pub type RenderFn = Box<dyn FnMut(&mut [f32], &Timing) + Send + 'static>;   // rt-critical
pub trait OutputStream: Send {
    fn config(&self) -> OutputConfig;
    fn play(&self) -> Result<(), OutputError>;   fn pause(&self) -> Result<(), OutputError>;
    fn now_ns(&self) -> u64;  fn latency_ns(&self) -> u64;
    fn poll_event(&mut self) -> Option<Event>;
}
pub trait AudioOutput { type Stream: OutputStream; fn open(&self, req: OutputRequest, render: RenderFn) -> Result<Self::Stream, OutputError>;
    fn select_device(&mut self, name: Option<&str>) -> Result<(), OutputError>; }  // provided: None ok, any name UnknownDevice

// cpal
CpalOutput::default() /* PipeWire, PulseAudio, ALSA; default device */;  CpalOutput::with_hosts(hosts: Vec<HostKind>) -> Self
pub enum HostKind { PipeWire, PulseAudio, Alsa };  CpalStream::host(&self) -> HostKind
// null (tests)
pub trait Clock: Send + Sync + 'static { fn now_ns(&self) -> u64; fn wait_until(&self, deadline: u64, stop: &AtomicBool); }
SystemClock (Default);  ManualClock (Default): advance(&self, d: Duration); advance_and_settle(&self, d: Duration, step: Duration)
pub struct NullOutput<C: Clock> { pub clock: Arc<C>, pub default_rate: u32, pub latency: Duration, pub xrun_every: u64, pub devices: Vec<String> }
NullOutput::new(clock: Arc<C>) -> Self        // 48 kHz, 20 ms latency, no xruns, devices ["null"] (empty: open/select fail NoDevice)
NullStream<C>::stall(&self, periods: u32);  NullStream<C>::set_hung(&self, hung: bool)
// monitor
XrunDetector::new(rate: u32, period_frames: u32) -> Self;  with_threshold(rate: u32, threshold_ns: i64) -> Self;
reset(&mut self);  observe(&mut self, callback_ns: u64, frames_before: u64) -> bool   // observe is rt-critical
```

## Invariants and contracts
- `RenderFn` runs on the audio thread (`rt-critical`): fill `out` completely (interleaved f32); no alloc, locks, syscalls, logging or panics.
- Streams start PAUSED; call `play()`.
- `select_device` checks the device exists now and pins later `open`s to it. cpal matching is exact and case-sensitive: a device id (`alsa:default`, `pipewire:output_default`) first, else a description, matched host by host in host order: the first host with any match decides, so one sink seen under both PipeWire and PulseAudio is not ambiguous (several on that host: `AmbiguousDevice` listing their ids; none on any host: `UnknownDevice` listing all ids). Devices are listed once there and the matched id is cached; `open` looks it up on its own host only. A named device overrides ADR 0003 §6's default-device behaviour: if it has vanished, `open` fails with `UnknownDevice`, with no fallback to the default or to another host.
- Call `poll_event` regularly from a non-real-time thread: it drains the lock-free event queue AND runs the `DEVICE_LOST_AFTER` watchdog. On `DeviceLost`: rebuild on the default device, pause, notify. On `DeviceChanged`: re-read latency.
- Read `Timing::latency_ns()` on every callback; it changes with the route (e.g. Bluetooth).
- Always use the sample rate from `OutputStream::config()`; `sample_rate: None` = device rate (PipeWire graph rate), never assume the file's. Resampling is the caller's job.
- `buffer_frames` is a hint: callbacks may be shorter/longer (ALSA via Pulse plugin ~2/3, Pulse host up to 2x). Fixed 1024 is always requested, never the host default (Pulse would buffer ~2 s).
- `NullStream` drop stops its driver thread. Dropping a stream stops callbacks.

## Gotchas
- Null backend with `ManualClock`: time only moves via `advance*`. Use `advance_and_settle` (panics after 10 s wall if the driver is stuck) so every callback in the interval is seen; plain `advance` does not wait.
- Event queue is bounded; dropped events are counted into `Event::Backend`.
- `XrunDetector` tolerates <=100 ppm clock drift; more can cause rare false xruns.
- `HostKind` variants resolve only if the cpal feature (`pipewire`/`pulseaudio`) is compiled in; others are skipped. `lento-engine`, `lento-control` and both apps forward these as their own `pipewire`/`pulseaudio` features (default on); the release tarball builds without `pipewire` (ADR 0009 amendment).

## Typical use (from `null.rs` tests)
```rust
let clock = Arc::new(ManualClock::default());
let mut s = NullOutput::new(clock.clone())
    .open(OutputRequest { sample_rate: None, channels: 2, buffer_frames: 480 },
          Box::new(move |buf, t| { /* fill buf; 960 samples */ }))?;
s.play()?;
clock.advance_and_settle(Duration::from_secs(1), Duration::from_millis(10)); // ~100 callbacks
while let Some(ev) = s.poll_event() { /* Event::Xrun ... */ }
```
