# `slowdown-dsp` context pack

Real-time DSP: time-stretch, the processing chain and the output limiter. No I/O, no threads.
Specs: `SPEC-DSP-001/002/030/031`, `SPEC-PLAY-020/021/030/040/041/050`. ADR 0001.

## `stretch`: the `Stretcher` trait (M1-03)
- `Stretcher` (pull model, planar `&[&[f32]]`): `set_speed(f64)`, `set_pitch_cents(f64)` (clamped,
  return the applied value), `latency() -> Latency {start_pad, start_delay}`, `process(input, last) -> consumed`
  (≤ `max_block` per call), `available() -> Option<usize>` (`None` = finished), `retrieve`, `study`
  (offline), `reset` (allocates: never on the RT thread), `live_changes_rt_safe()`.
- `RubberBand::new(StretchConfig {sample_rate, channels ≤ 8, max_block, mode}, RubberBandEngine)`;
  then `warm_up(&mut s)` off-thread before real-time use (R3 makes ~40k allocations on first calls).
- `RubberBandEngine::{R3Finer, R3Short, R2Mixed}`. **Quality → engine:** `RubberBandEngine::for_quality(q)`
  = `q.engine().into()`. The policy is `slowdown_types::Quality::engine` (one line); `From<StretchEngineKind>`
  is the one-to-one translation. R2's live speed changes allocate (`live_changes_rt_safe() == false`).

## `chain`: `Chain<Src: Source, S: Stretcher>` (M1-06a)
Source → [v1 channel matrix] → stretcher → [v1 EQ] → [count-in] → volume → limiter → out.
- `Source::read(&mut self, out: &mut [f32]) -> SourceRead::{Frames(n), NotReady, End}`: interleaved, whole
  frames, `rt-critical`. The engine implements it over `decode::Cursor` (loop crossfades live there).
- `Chain::new(source, warmed_stretcher)` (allocates; channels/rate/block from `stretcher.config()`).
- `process(&mut out_interleaved) -> Rendered {frames, starved, ended}`, `rt-critical`, any block size.
  `frames < requested` only when `ended`. `starved` = silence written during a source underrun.
- Parameters (all `rt-critical`): `set_speed(Speed)`, `set_pitch(Pitch)`, `set_volume_db(f32)`
  (−∞ = mute … 0 dB, clamped; 20 ms raised-cosine ramp), `set_bypass(bool)`, `set_limiter(bool)`.
- `swap_stretcher(new) -> Result<(), SwapError::{Busy, Mismatch}>` then `take_retired()` (drop it off-thread).
  Use for quality changes, seeks (a reset spare) and engines whose live changes aren't RT-safe.
- `stretch_change_pending()`: the engine can't change live and the stored speed/pitch differ → build, warm
  and swap a new instance with `speed()`/`pitch()`.
- `gain_reduction_db()` (max over the last `process`), `latency_frames()` (limiter look-ahead; add it to
  position reporting), `stretcher_mut()` (e.g. `study` before offline render), `source_mut()`.

**Invariants / gotchas**
- Block-size independent: the stretcher is fed whole `max_block` blocks only when it runs dry; ramps and
  switches count frames. Same parameter calls at the same output frames → identical output.
- Real-time mode: the chain feeds `start_pad` zeros and drops `start_delay` frames itself (ADR 0001 §5). In
  real-time mode the stretcher emits extra frames after the end; render must cut to `round(len / speed)`
  (plus `latency_frames()` at the start). Offline mode: no pad/drop.
- Bypass and swaps fade 5 ms down, switch at silence, 5 ms up. Content may jump by the stretcher's
  buffering (tens of ms), never clicks. Requested before the first output frame, they apply at once.
- Bypass keeps volume and the limiter; while bypassed, an RT-safe stretcher is set to 1.0×/0 c and kept fed so
  it is current on return; stored speed/pitch never change.
- End of stream: the limiter delay is flushed with silence before `ended`.

## `limiter`: `Limiter` (M1-06b)
- `Limiter::new(sample_rate, channels)`; `process(&mut frame)` per interleaved frame (`rt-critical`),
  `latency()` (4 ms), `set_enabled`, `take_gain_reduction_db()` (max since last call, then resets).
- Ceiling `CEILING_DBFS` = −1 dBFS sample peak; release τ `RELEASE_MS` = 100 ms; `CLIP_INDICATOR_DB` = 6.
- Linked channels. Below the ceiling it is bit-exact (only delayed). Off: gain 1, clamp to `HARD_CLAMP` ±1.0.
