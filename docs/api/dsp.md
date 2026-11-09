# slowdown-dsp
Real-time DSP. Currently only `stretch`: engine-agnostic time-stretch + pitch shift over Rubber Band. No I/O, starts no threads. Package `slowdown-dsp` (links librubberband via bindgen/pkg-config; feature `static`).

## Public API (`slowdown_dsp::stretch`)
```rust
pub const SPEED_RANGE: (f64, f64) = (0.2, 2.0);  pub const MAX_PITCH_CENTS: f64 = 1250.0;  pub const MAX_CHANNELS: usize = 8;
pub enum ProcessMode { RealTime, Offline }     // Offline: call study() first; output is exactly round(len/speed) frames
pub struct StretchConfig { pub sample_rate: u32, pub channels: usize, pub max_block: usize, pub mode: ProcessMode }  // Copy
pub struct Latency { pub start_pad: usize, pub start_delay: usize }   // feed start_pad silent frames, drop first start_delay output frames
pub enum StretchError { InvalidConfig(&'static str), EngineFailed }
pub enum RubberBandEngine { R3Finer, R3Short, R2Mixed }
pub struct RubberBand;  RubberBand::new(cfg: StretchConfig, engine: RubberBandEngine) -> Result<Self, StretchError>;  engine(&self) -> RubberBandEngine

pub trait Stretcher: Send {
    fn config(&self) -> StretchConfig;
    fn configure(&mut self, cfg: StretchConfig) -> Result<(), StretchError>;   // allocates
    fn live_changes_rt_safe(&self) -> bool;
    fn set_speed(&mut self, speed: f64) -> f64;           // 1.0 = original; returns applied (clamped) value
    fn set_pitch_cents(&mut self, cents: f64) -> f64;
    fn speed(&self) -> f64;  fn pitch_cents(&self) -> f64;          // rt-critical
    fn latency(&self) -> Latency;  fn samples_required(&self) -> usize;   // rt-critical
    fn study(&mut self, _input: &[&[f32]], _last: bool) {}
    fn set_expected_input_duration(&mut self, _frames: usize) {}
    fn process(&mut self, input: &[&[f32]], last: bool) -> usize;   // frames consumed
    fn available(&self) -> Option<usize>;                           // None once drained after last
    fn retrieve(&mut self, output: &mut [&mut [f32]]) -> usize;     // frames written
    fn reset(&mut self);
}
pub fn warm_up<S: Stretcher + ?Sized>(s: &mut S)
```
Audio is non-interleaved: one slice per channel, all equal length.

## Invariants and contracts
- Build (`RubberBand::new`) and `warm_up` OFF the real-time thread (R3 allocates heavily in its first ~10 blocks), then move to the DSP thread. `warm_up` is a no-op in `Offline` mode.
- After `warm_up`, `process`, `retrieve`, `available`, `latency`, `samples_required`, `speed`, `pitch_cents` are `rt-critical` (no alloc/locks/panics). Tested with `testkit::rt::count_allocs` in `crates/dsp/tests/no_alloc.rs`.
- `process` consumes AT MOST `max_block` frames and returns the count. Loop: feed the rest in later calls and `retrieve` in between. If the block was over-long, `last` does NOT take effect.
- `set_speed`/`set_pitch_cents` are rt-critical only if `live_changes_rt_safe()` (false for `R2Mixed`). When false, build+warm up a new instance off-thread and swap it in.
- `set_speed`/`set_pitch_cents` clamp to `SPEED_RANGE` / +-`MAX_PITCH_CENTS`; non-finite is ignored (current value returned).
- `reset` and `configure` allocate: never on the RT thread. Swap in a spare instance reset off-thread (ADR 0001 section 4).
- Real-time alignment: feed `latency().start_pad` frames of silence first, then discard `start_delay` output frames. `Offline` needs no alignment.
- Wrong channel count: `process` returns 0, `retrieve` returns 0. `RubberBand` is `Send`, not `Sync`.
- After `process(.., last=true)` further `process` calls are no-ops until `reset`.

## Gotchas
- `R2Mixed` is for internal comparison only (not user-selectable); R2 speed changes allocate. Map from `slowdown_types::Quality::engine()` -> `StretchEngineKind` 1:1 with `RubberBandEngine`.
- `lib.rs` doc mentions EQ/karaoke/limiter; those modules do not exist yet.
- `channels` must be `1..=8`; `sample_rate` and `max_block` must be > 0 (`InvalidConfig`).

## Typical use (from `tests/stretch.rs`; offline)
```rust
let cfg = StretchConfig { sample_rate: 48_000, channels: 2, max_block: 512, mode: ProcessMode::Offline };
let mut s = RubberBand::new(cfg, RubberBandEngine::R3Finer)?;
s.set_speed(0.75);
s.set_pitch_cents(300.0);
// study(&input, true); then loop process(blocks, last)/retrieve until available() == None
```
Real-time: `let mut s = RubberBand::new(cfg_rt, e)?; warm_up(&mut s);` then move to the DSP thread.
