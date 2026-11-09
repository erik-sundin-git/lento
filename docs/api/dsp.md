# slowdown-dsp
Real-time DSP: `stretch` (engine-agnostic time-stretch + pitch shift over Rubber Band), `chain` (the MVP processing chain, SPEC-DSP-001) and `limiter` (SPEC-DSP-030/031). No I/O, starts no threads. Package `slowdown-dsp` (links librubberband via bindgen/pkg-config; feature `static`). Depends on `slowdown-types` (`Speed`, `Pitch`, `Quality`).

## Public API (`slowdown_dsp::stretch`)
```rust
pub const SPEED_RANGE: (f64, f64) = (0.2, 2.0);  pub const MAX_PITCH_CENTS: f64 = 1250.0;  pub const MAX_CHANNELS: usize = 8;
pub enum ProcessMode { RealTime, Offline }     // Offline: call study() first; output is exactly round(len/speed) frames
pub struct StretchConfig { pub sample_rate: u32, pub channels: usize, pub max_block: usize, pub mode: ProcessMode }  // Copy
pub struct Latency { pub start_pad: usize, pub start_delay: usize }   // feed start_pad silent frames, drop first start_delay output frames
pub enum StretchError { InvalidConfig(&'static str), EngineFailed }
pub enum RubberBandEngine { R3Finer, R3Short, R2Mixed }
RubberBandEngine::for_quality(q: Quality) -> RubberBandEngine;  impl From<StretchEngineKind> for RubberBandEngine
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

## Public API (`slowdown_dsp::chain`, re-exported at the crate root)
```rust
pub const VOLUME_RAMP_MS: f64 = 20.0;  pub const SWITCH_FADE_MS: f64 = 5.0;
pub enum SourceRead { Frames(usize), NotReady, End }
pub trait Source: Send { fn read(&mut self, out: &mut [f32]) -> SourceRead; }   // interleaved whole frames; rt-critical
pub struct Rendered { pub frames: usize, pub starved: usize, pub ended: bool }
pub enum SwapError<S> { Busy(S), Mismatch(S) }
pub struct Chain<Src: Source, S: Stretcher>;
Chain::new(source: Src, stretcher: S) -> Self              // allocates; channels/rate/block from stretcher.config()
fn process(&mut self, out: &mut [f32]) -> Rendered         // interleaved, any length; rt-critical
fn set_speed(&mut self, Speed);  fn set_pitch(&mut self, Pitch);   // rt-critical
fn set_volume_db(&mut self, f32);                         // NEG_INFINITY (mute) ..= 0 dB, clamped; NaN ignored
fn set_bypass(&mut self, bool);  fn set_limiter(&mut self, bool);
fn swap_stretcher(&mut self, new: S) -> Result<(), SwapError<S>>;  fn take_retired(&mut self) -> Option<S>;
fn stretch_change_pending(&self) -> bool;
fn speed(&self) -> Speed;  fn pitch(&self) -> Pitch;  fn volume_db(&self) -> f32;  fn bypass(&self) -> bool;  fn limiter(&self) -> bool;
fn gain_reduction_db(&self) -> f32;                       // max during the last process()
fn latency_frames(&self) -> usize;                        // limiter look-ahead
fn stretcher_mut(&mut self) -> &mut S;  fn source_mut(&mut self) -> &mut Src;
```

## Public API (`slowdown_dsp::limiter`)
```rust
pub const CEILING_DBFS: f32 = -1.0;  pub const LOOKAHEAD_MS: f64 = 4.0;  pub const RELEASE_MS: f64 = 100.0;
pub const CLIP_INDICATOR_DB: f32 = 6.0;  pub const HARD_CLAMP: f32 = 1.0;
pub struct Limiter;  Limiter::new(sample_rate: u32, channels: usize) -> Self   // allocates
fn process(&mut self, frame: &mut [f32]);   // one interleaved frame in place, delayed by latency(); rt-critical
fn latency(&self) -> usize;  fn set_enabled(&mut self, bool);  fn enabled(&self) -> bool;
fn take_gain_reduction_db(&mut self) -> f32;   // max since last call (>= 0), then resets
```

## Invariants and contracts
- Build (`RubberBand::new`) and `warm_up` OFF the real-time thread (R3 allocates heavily in its first ~10 blocks), then move to the DSP thread. `warm_up` is a no-op in `Offline` mode.
- After `warm_up`, `process`, `retrieve`, `available`, `latency`, `samples_required`, `speed`, `pitch_cents` are `rt-critical` (no alloc/locks/panics). Tested with `testkit::rt::count_allocs` in `crates/dsp/tests/no_alloc.rs`.
- `process` consumes AT MOST `max_block` frames and returns the count. Loop: feed the rest in later calls and `retrieve` in between. If the block was over-long, `last` does NOT take effect.
- `set_speed`/`set_pitch_cents` are rt-critical only if `live_changes_rt_safe()` (false for `R2Mixed`). When false, build+warm up a new instance off-thread and swap it in.
- `set_speed`/`set_pitch_cents` clamp to `SPEED_RANGE` / +-`MAX_PITCH_CENTS`; non-finite is ignored (current value returned).
- `reset` and `configure` allocate: never on the RT thread. Swap in a spare instance reset off-thread (ADR 0001 section 4).
- Real-time alignment: feed `latency().start_pad` frames of silence first, then discard `start_delay` output frames. `Offline` needs no alignment. **`Chain` does this itself**, for every swapped-in instance too.
- Wrong channel count: `process` returns 0, `retrieve` returns 0. `RubberBand` is `Send`, not `Sync`.
- After `process(.., last=true)` further `process` calls are no-ops until `reset`.
- **Chain order:** Source → [v1 channel matrix] → stretcher → [v1 EQ] → [count-in] → volume → limiter. One `Chain` serves live and render (SPEC-EXP-001).
- **Chain is block-size independent:** the stretcher is fed whole `max_block` blocks only when it runs dry; ramps and switches count frames. The same parameter calls at the same output frames give identical output for any block size.
- **Chain `process` never allocates** (tested at speed/pitch extremes, with bypass toggles and a swap). `Rendered.frames < requested` only when `ended`; `starved` counts silence written during a source `NotReady`.
- **Live speed/pitch:** passed to the engine at once if `live_changes_rt_safe()`; otherwise only stored, never sent from `process`, and `stretch_change_pending()` turns true. Then build + warm a new instance with `chain.speed()`/`chain.pitch()` off-thread and `swap_stretcher` it.
- **Bypass / swap:** the output fades 5 ms down, switches at silence, 5 ms up. Content may jump by the stretcher's buffering (tens of ms), like a seek, but never clicks. If requested before the first output frame, they apply at once (a render can start bypassed). Bypass keeps volume and limiter, never changes the stored speed/pitch; an RT-safe stretcher runs at 1.0×/0 c and stays fed while bypassed.
- **Limiter:** on by default; linked channels; below −1 dBFS the signal passes bit-exact (only delayed). Off: gain 1 and a hard clamp to ±1.0 (SPEC-DSP-031). End of stream flushes its delay with silence before `ended`.

## Gotchas
- `R2Mixed` is for internal comparison only (not user-selectable); R2 speed changes allocate. Quality → engine: the policy is the one line in `slowdown_types::Quality::engine()`; use `RubberBandEngine::for_quality(q)`.
- `channels` must be `1..=8`; `sample_rate` and `max_block` must be > 0 (`InvalidConfig`).
- `swap_stretcher` returns `Busy` until the previous retired instance is taken; drop retired instances OFF the RT thread (dropping frees memory). `Mismatch` if rate/channels/`max_block` differ.
- Position reporting must add `chain.latency_frames()` (4 ms) on top of output latency (SPEC-PLAY-012).
- Real-time-mode stretchers emit thousands of extra frames after the end: a render must cut the output to `latency_frames() + round(len / speed)`. Offline mode: `study` via `stretcher_mut()` first.
- Seeking: seek the source with `source_mut()` and swap in a reset spare stretcher; there is no in-chain seek yet (M1-09b).

## Typical use
```rust
let cfg = StretchConfig { sample_rate: 48_000, channels: 2, max_block: 512, mode: ProcessMode::RealTime };
let mut s = RubberBand::new(cfg, RubberBandEngine::for_quality(Quality::Best))?;
warm_up(&mut s);                                   // off the RT thread
let mut chain = Chain::new(my_source, s);          // then move to the DSP thread
chain.set_speed(Speed::from_percent(70.0).value);
let r = chain.process(&mut out_interleaved);       // rt-critical, any block size
```
