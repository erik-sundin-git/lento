# lento-dsp
Real-time DSP: `stretch` (engine-agnostic time-stretch + pitch shift over Rubber Band), `chain` (the processing chain, SPEC-DSP-001), `eq` (SPEC-DSP-010..012), `matrix` (channel modes, balance, SPEC-PLAY-051/052) and `limiter` (SPEC-DSP-030/031). No I/O, starts no threads. Package `lento-dsp` (links librubberband via bindgen/pkg-config; feature `static`). Depends on `lento-types` (`Speed`, `Pitch`, `Quality`).

## Summary
Real-time DSP with no I/O and no threads: time-stretch and pitch shift behind the `Stretcher` trait (Rubber Band), the `Chain`, EQ, channel matrix, limiter, loop reader, gap and count-in, loudness.
- `Chain<Src, S>::new(source, stretcher)`; `process(&mut out) -> Rendered` (interleaved, any block size); setters `set_speed`, `set_pitch`, `set_volume_db`, EQ, channel mode, balance, bypass, limiter, gap, count-in.
- Chain order: source, channel matrix, stretcher, EQ, gap/count-in, volume, limiter. One `Chain` serves live playback and render.
- `Stretcher` trait; `RubberBand::new(cfg, RubberBandEngine::for_quality(q))`; `warm_up(&mut s)`; `stretch::build_live(rate, channels, quality)` is THE live and export stretcher.
- `LoopReader<R: SeekSource>` crossfades loop wraps before the stretcher (never reset the stretcher on a wrap); `Source` / `SeekSource` are the input traits.
- `StemMix` (M5-05, SPEC-DSP-041): a `SeekSource` summing N ≥ 1 16-bit stems (held in a shared, immutable `StemPcm`, one `Arc<[i16]>` per stem: live and export mixes share them, M5-16) with per-stem gain/mute/solo (20 ms glides, never clipped; gains below −150 dB are silence; a change mid-glide restarts the raised cosine from the current value, continuous but with a slope step); the source is `LoopReader<StemMix>`, setters via `chain.source_mut().inner_mut()`.
- Nested stems (M7-03): `StemPcm::nested(names) -> Result<_, StemMixError::NameCount>` records parent indices, `parents()`, `resolve(&levels)` applies `lento_types::resolve_nested`; the mix itself only ever gets plain per-stem levels (the rule runs on the caller's thread).
- `resample::resample(&[f32] interleaved, channels, from, to) -> Vec<f32>` (M5-18, moved from render): offline polyphase windowed sinc, `round(frames*to/from)` frames, allocates; used by render (Opus/MP3/out_rate) and the stem separator.
- `Eq`, `Limiter`, `Matrix`, `ChannelMode`, `GapLen`, `loudness::integrated_lufs`.
- Real-time: the `rt-critical` methods never allocate, lock or panic. `RubberBand::new`, `warm_up`, `configure`, `reset` and `Chain::new` allocate: do them off the RT thread, then swap in with `swap_stretcher` / `take_retired`.
- `set_speed` / `set_pitch_cents` are rt-safe only if `live_changes_rt_safe()` (not `R2Mixed`); otherwise build, warm and swap a spare (`stretch_change_pending()`).
- `process` takes at most `max_block` frames per call. `Stretcher` audio is non-interleaved, `Chain` audio is interleaved.
- A wrapper `Source` must forward `take_seam`, or gaps and count-ins are lost.
- Speed is a ratio (0.2..=2.0), pitch is in cents (+-1250); `channels` 1..=8. Real-time stretchers emit extra frames after the end: a render must cut the output.
- Neutral settings (100%, 0 c) and bypass play a dry lane (Rubber Band R3 is not transparent at 100%).
- Depends on: `lento-types`, Rubber Band. Used by: engine, render, stems (`resample`). Frontends never depend on it.

## Public API (`lento_dsp::stretch`)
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
    fn onset_bias(&self) -> f64 { 0.0 }   // output s a transient's audible onset plays after its stamp (<0 early); rt-critical, pure
    fn set_formant_preserved(&mut self, _on: bool) -> bool { false }  // SPEC-PLAY-030 AC6; default no-op (Signalsmith-ready);
    fn formant_preserved(&self) -> bool { false }                     // RubberBand: formant option, kept across configure; rt-critical
    fn latency(&self) -> Latency;  fn samples_required(&self) -> usize;   // rt-critical
    fn study(&mut self, _input: &[&[f32]], _last: bool) {}
    fn set_expected_input_duration(&mut self, _frames: usize) {}
    fn process(&mut self, input: &[&[f32]], last: bool) -> usize;   // frames consumed
    fn available(&self) -> Option<usize>;                           // None once drained after last
    fn retrieve(&mut self, output: &mut [&mut [f32]]) -> usize;     // frames written
    fn reset(&mut self);
}
pub fn warm_up<S: Stretcher + ?Sized>(s: &mut S)
pub fn onset_bias(table: &[(f64, f64)], speed: f64, cents: f64) -> f64   // (internal speed, ms) table -> s: table(speed/p)/p, p = 2^(cents/1200); held at the ends; rt-critical
pub const LIVE_BLOCK: usize = 512;   // block grid of live playback and the default export
pub fn build_live(sample_rate: u32, channels: usize, q: Quality) -> Result<RubberBand, StretchError>  // RealTime, LIVE_BLOCK, warmed; allocates
```
Audio is non-interleaved: one slice per channel, all equal length.

## Public API (`lento_dsp::chain`, re-exported at the crate root)
```rust
pub const VOLUME_RAMP_MS: f64 = 20.0;  pub const MAX_VOLUME_DB: f32 = 12.0;  pub const CROSSFADE_MS: f64 = 15.0;  pub const NEUTRAL_HOLD_MS: f64 = 250.0;
pub const HISTORY_SECONDS: f64 = 2.0;  pub const HISTORY_FRAMES: usize = 65_536 /* minimum */;  pub const RETIRE_SLOTS: usize = 4;
pub enum SourceRead { Frames(usize), NotReady, End }
pub trait Source: Send { fn read(&mut self, out: &mut [f32]) -> SourceRead;    // interleaved whole frames; rt-critical
    fn take_seam(&mut self) -> Option<Seam> { None } }                          // oldest wrap/loop start not yet taken; rt-critical
pub struct Seam { pub at: u64, pub resume: u64, pub a: u64, pub start: bool }  // stream frames: crossfade start, next pass start, A; start = seek_loop_start
pub struct Rendered { pub frames: usize, pub starved: usize, pub ended: bool }
pub enum SwapError<S> { Mismatch /* instance retired */, RetireFull(S) /* handed back */ }
pub struct Chain<Src: Source, S: Stretcher>;
Chain::new(source: Src, stretcher: S) -> Self              // allocates; channels/rate/block from stretcher.config()
fn process(&mut self, out: &mut [f32]) -> Rendered         // interleaved, any length; rt-critical
fn set_speed(&mut self, Speed);  fn set_pitch(&mut self, Pitch);   // rt-critical
fn set_volume_db(&mut self, f32);                         // NEG_INFINITY (mute) ..= MAX_VOLUME_DB (+12), clamped; NaN ignored
// M4-05, all rt-critical. EQ: setters return the stored (clamped, 0.5 dB) value; ramped 20 ms.
fn set_eq_band(&mut self, band: usize, db: f32) -> f32;  fn set_eq_bands(&mut self, &[f32; BANDS]);  fn set_eq_preamp(&mut self, f32) -> f32;
fn apply_eq_preset(&mut self, &Preset);  fn set_eq_bypass(&mut self, bool);  fn eq(&self) -> &Eq;  fn eq_bypass(&self) -> bool;
fn reset_effects(&mut self);                              // clears EQ filter state (keeps gains); the engine calls it on a hard seek
// Matrix (SPEC-PLAY-051/052/042): applied at the next grid point.
fn set_channel_mode(&mut self, ChannelMode);  fn set_balance(&mut self, f32);  fn set_mono_processing(&mut self, bool);
fn channel_mode(&self) -> ChannelMode;  fn balance(&self) -> f32;  fn mono_processing(&self) -> bool;   // requested values
fn stretch_channels_pending(&self) -> Option<usize>;      // Some(n): build an n-channel (1 or chain channels) engine and swap it
fn set_bypass(&mut self, bool);  fn set_limiter(&mut self, bool);
fn set_gap(&mut self, GapLen);  fn set_beat_secs(&mut self, f64);   // rt-critical; beat in song seconds (60/BPM or (B-A)/beats_per_loop)
fn set_count_in(&mut self, beats: u8, every_pass: bool);  fn start_count_in(&mut self)   // rt-critical
fn play_cue(&mut self, pcm: Box<[f32]>) -> Option<Box<[f32]>>  // rt-critical (M4-17c): mono cue at the chain's rate, mixed once into every channel just before volume and the limiter (like the clicks: no speed, pitch or EQ); restarts; returns the replaced buffer to drop off-thread; never used by render
#[must_use] fn swap_stretcher(&mut self, new: S) -> Result<(), SwapError<S>>;  fn take_retired(&mut self) -> Option<S>;
fn stretch_change_pending(&self) -> bool;
fn speed(&self) -> Speed;  fn pitch(&self) -> Pitch;  fn volume_db(&self) -> f32;  fn bypass(&self) -> bool;  fn limiter(&self) -> bool;
fn gain_reduction_db(&self) -> f32;                       // max over the last process() call only (each call replaces it; a slower meter keeps its own max); f32::to_bits for an atomic
fn clipping(&self) -> bool;                                // clip light: gain_reduction_db() > CLIP_INDICATOR_DB (6 dB)
fn latency_frames(&self) -> usize;                        // limiter look-ahead, output delay after source_position()
fn source_position(&self) -> f64;                         // source frame the next output frame plays (playhead)
fn plays_dry(&self) -> bool;                              // dry lane audible (bypass, or neutral held 250 ms)
fn stretcher(&self) -> &S;  fn stretcher_mut(&mut self) -> &mut S;  fn source_mut(&mut self) -> &mut Src;
```

## Public API (`lento_dsp::loop_reader`; `LoopReader`, `SeekSource` at the root)
```rust
pub const LOOP_XFADE_MS: f64 = 10.0;  pub const LOOP_XFADE_RANGE_MS: (f64, f64) = (5.0, 20.0);  pub const MAX_PRE_ROLL_SECS: f64 = 10.0;
pub trait SeekSource: Source { fn seek(&mut self, frame: u64); }   // rt-critical
pub struct LoopReader<R: SeekSource>;  impl Source;  LoopReader::new(inner: R, sample_rate: u32, channels: usize) -> Self  // allocates
fn seek(&mut self, frame: u64);  fn set_loop(&mut self, Option<LoopRegion>);  fn set_crossfade_ms(&mut self, f64)  // rt-critical
fn set_pre_roll(&mut self, secs: f64, every_pass: bool);  fn seek_loop_start(&mut self) -> Option<u64>  // rt-critical; seeks to A - pre-roll (>= 0)
fn wrap_counter(&self) -> Arc<AtomicU64>;  fn position(&self) -> u64    // wraps so far (Release); song frame read next
fn inner(&self) -> &R;  fn inner_mut(&mut self) -> &mut R   // rt-critical; for the source's own setters (StemMix), never to seek or read it
```
- The chain's source: `Chain<LoopReader<_>, _>`, setters via `source_mut()`. Wrap: the X frames before B crossfade (equal power) with the X frames *leading into* A, then reading goes on at A; a pass is exactly B − A frames, A plays at full level. X = setting, ≤ loop/4. Never touches the stretcher.
- `set_loop` applies at once to what is not yet read: the next wrap goes to the new A; a B behind the playhead (or within X) wraps at once if it was looping or headed for B; a loop wholly behind a playhead that had left the loop is not entered. `seek` arms it if before B; it cancels a crossfade under way, while `set_loop` (even `None`) lets it finish into the old A. A B moved to within X of the playhead lets up to X frames past the new B be heard.
- `wraps` counts every wrap since `new` and is never reset by `set_loop`: the engine keeps a baseline to number passes from the loop start (SPEC-LOOP-002 AC5). The chain's `source_position()` counts frames read from the reader (monotonic across wraps), not song frames. - Pre-roll (SPEC-LOOP-010): song seconds, clamped 0–10 s, converted to frames in the setter (no allocation). `seek_loop_start` starts the first pass at A − pre-roll (clamped to 0; call it for play from A, loop recall, trainer start). With `every_pass` each wrap goes to A − pre-roll instead of A (from the next wrap), crossfading into it exactly as into A, so a pass is B − A + pre-roll frames; the wrap counter is unchanged (pre-roll is not a pass). For `set_loop`, a playhead in the pre-roll counts as inside the loop.

## Public API (`lento_dsp::stem_mix`; `StemMix`, `StemMixError`, `StemPcm` at the root; M5-05, M5-16)
```rust
pub const STEM_RAMP_MS: f64 = 20.0;  pub const MAX_STEM_GAIN_DB: f32 = 6.0;
pub enum StemMixError { NoStems, InvalidConfig, PartialFrame { stem }, LengthMismatch { stem }, NameCount }
pub struct StemMix;  impl Source, SeekSource;   // read/seek rt-critical; take_seam: default (never wraps)
pub struct StemPcm;  impl Clone (shares the buffers, no sample copied), Debug   // M5-16
StemPcm::new(stems: Vec<Vec<i16>>, sample_rate: u32, channels: usize) -> Result<Self, StemMixError>  // allocates; copies each Vec once into its Arc
StemPcm::from_f32(stems: &[&[f32]], sample_rate, channels) -> Result<..>   // round(x·32768), clipped to i16; non-finite → 0; straight into the Arcs
fn stems(&self) -> usize;  fn samples(&self, stem) -> Option<&[i16]>;  fn channels(&self) -> usize;  fn sample_rate(&self) -> u32;  fn frames(&self) -> u64
StemMix::from_pcm(pcm: &StemPcm) -> Self   // neutral mix sharing the buffers (allocates only the per-stem state)
fn shares(&self, pcm: &StemPcm) -> bool   // reads the very buffers of `pcm` (Arc::ptr_eq per stem)
StemMix::new(stems: Vec<Vec<i16>>, sample_rate: u32, channels: usize) -> Result<Self, StemMixError>  // = StemPcm::new + from_pcm
StemMix::from_f32(stems: &[&[f32]], sample_rate, channels) -> Result<..>   // = StemPcm::from_f32 + from_pcm
fn set_gain_db(&mut self, stem: usize, db: f32) -> Option<f32>;  // rt-critical; ≤ +6 (clamped), NEG_INFINITY = silent, NaN ignored; None: no such stem
fn set_mute(&mut self, stem: usize, bool);  fn set_solo(&mut self, stem: usize, bool)   // rt-critical; bad index ignored
fn gain_db(&self, usize) -> Option<f32>;  fn muted(&self, usize) -> bool;  fn soloed(&self, usize) -> bool
fn stems(&self) -> usize;  fn channels(&self) -> usize;  fn sample_rate(&self) -> u32;  fn frames(&self) -> u64;  fn position(&self) -> u64
```
- SPEC-DSP-001 stage 2: `Chain<LoopReader<StemMix>, _>`; loop crossfades and seeks act on the mixed signal. The engine reaches the setters with `chain.source_mut().inner_mut()`; no other chain access is needed.
- Effective gain: any solo → only soloed stems play, at their gains (solo overrides mute); else unmuted stems play. Every change glides 20 ms (raised cosine, SPEC-DSP-002; no clicks at full scale with the testkit detector). Glides count frames read: a loop wrap reads its ≤ 20 ms crossfade twice, so a glide is never shorter than 10 ms of output. Settings made before the first `read` apply at once (render and live start alike).
- **No clipping:** i16 `s` plays as `s / 32768`; the sum can exceed ±1.0 and is left to the limiter (or its hard clamp). Neutral (0 dB, nothing muted/soloed) equals the plain sum of the 16-bit stems (tested within −90 dBFS for 1, 3, 4, 5 stems).
- N is any count ≥ 1 (tested with 3 and 5); all stems share rate, channels and length (checked in `StemPcm`). Memory: a 4-minute stereo 44.1 kHz song with 4 stems is about 85 MB of i16, held once however many mixes read it (live chain, export); the buffers are written at construction, so they are resident before playback. A `StemMix` may hold the last reference to the buffers: drop it off the real-time thread (the engine trashes old chains).
- Cost per 512-frame stereo block at 44.1 kHz (11.6 ms), release, `mixer_cost_per_block_for_4_and_8_stems`: settled 4 stems ≈ 2 µs, 8 stems ≈ 2–5 µs; with every stem gliding (a `cos` per frame per stem) 4 stems ≈ 17–19 µs, 8 stems ≈ 20–40 µs, worst ≈ 0.1 ms (host preemption aside). Debug: 40–230 µs mean (≤ 2 % of the block). A silent settled stem (muted, unsoloed, −∞) costs nothing.

## Public API (`lento_dsp::gap`; `GapLen` at the root)
```rust
pub enum GapLen { Seconds(f64) /* output time, 0-10 */, Beats(f64) /* 0-256 */ }
pub const MAX_GAP_SECS: f64 = 10.0;  pub const MAX_GAP_BEATS: f64 = 256.0;  pub const MAX_COUNT_IN: u8 = 8;  pub const MAX_BEAT_SECS: f64 = 10.0;
```
- Stage after the stretcher, before volume/limiter (SPEC-LOOP-011/012/032). `LoopReader` queues a `Seam` per wrap and per `seek_loop_start` (64 deep, like the chain's queue); the chain takes them after its reads and finds the seam in **output** time from the per-frame source stamps of the audible lane (so the stretcher's latency is accounted for). Fade gains are computed per frame from its stamp: fade-out over the wrap crossfade's length ending at the frame that plays `at`, the gap holds every lane (output silence; not counted as `starved`), then the fade-in runs over the crossfade itself (`at..resume`), so the next pass's first frame plays at full level exactly one gap later at any speed and crossfade setting. While a gap or count-in is set, the chain reads the source to `playhead + 2 × (block + 20 ms)` at each grid point, so a wrap is known before its fade starts (block-size independent).
- **A wrapper `Source` must forward `take_seam`**, or gaps and count-ins are silently lost. `render::driver::RangeSource` (wrapped by `render::looping::PassSource`, which forwards it) and `engine::audio::rt::CursorSource` are inner sources; the engine's `LoopSource` wraps a `LoopReader` and forwards it (M2-07a2).
- Gap seconds are output time; beats are `n × beat_secs / speed`. Beat length is clamped to 0–10 s (0 turns gaps in beats and the count-in off); a gap is capped at 1 h. Count-in clicks (880 Hz, beat 1 at 1760 Hz, 25 ms, −6 dBFS peak) are generated in the stage: no EQ or pitch, but volume and limiter apply. The last click is one beat before the output frame that plays **A** (also with pre-roll every pass: the pre-roll plays under the last beats; owner decision 2026-11-12); the gap is lengthened to `max(gap, n beats − pre-roll)`. `start_count_in` arms a count-in for the next `seek_loop_start` seam: audio still in the stretcher from before the seek plays first (unfaded: the caller fades its seek), then the clicks.
- **Onset bias (M2-05b3).** The chain's stamps match each engine's own offline output (±0.1 ms): the bias is Rubber Band's. R3 plays a transient's energy early at low speed; the count-in is placed `Stretcher::onset_bias()` after the stamp of A (audible lane only: dry is 0), and the gap is lengthened by an early bias so the first click is never cut. "Audible onset" = `testkit::audible_onsets` (−10 dB of the transient's 1 ms peak). R3 finer −5.8/−0.4/−0.4 ms at 50/100/150 % (−30 at 20 %), R3 short −6.4/−1.4/−4.8 (−48 at 20 %; doubles transients below ~40 %; table to the first). The default `onsets` detector times −60 dBFS pre-ringing instead (R3 finer −22/−7/−6 ms, ±3–5 ms per transient), which is not the audible onset. Residual per pass ≤ 2 ms except R3 short at 50 % (per-transient spread ±2.7 ms; −2.2 ms seen). Tables in `stretch/onset.rs`; re-measure with the ignored `onset_bias_table_matches_the_engines` test (`tests/stretch.rs`). R2 is not calibrated (0). The bias is taken from the lane that will play A (a running crossfade's target) when the seam is popped; switches never start during a gap rest (the grid pauses), but one that starts after the rest and before A (only with a pre-roll covering the count-in) leaves the clicks on the old engine's bias (known limit; up to 18 ms for R3 finer↔short at 20 %). Stamps vs each engine's offline output: ≤ 1 sample (`chain_stamps_match_the_offline_engine`, sweep ignored). A new engine (Signalsmith) measures its own table the same way and returns it from `onset_bias`.
- Settings apply from the next wrap; the speed is the chain's (1.0 while dry plays). `source_position()` holds during a gap; a render's output is longer by the gaps (M2-07a).

## Public API (`lento_dsp::limiter`)
```rust
pub const CEILING_DBFS: f32 = -1.0;  pub const LOOKAHEAD_MS: f64 = 4.0;  pub const RELEASE_MS: f64 = 100.0;
pub const CLIP_INDICATOR_DB: f32 = 6.0;  pub const HARD_CLAMP: f32 = 1.0;
pub struct Limiter;  Limiter::new(sample_rate: u32, channels: usize) -> Self   // allocates
fn process(&mut self, frame: &mut [f32]);   // one interleaved frame in place, delayed by latency(); rt-critical
fn latency(&self) -> usize;  fn set_enabled(&mut self, bool);  fn enabled(&self) -> bool;
fn take_gain_reduction_db(&mut self) -> f32;   // max since last call (>= 0), then resets
```

## Public API (`lento_dsp::matrix`; `ChannelMode`, `Matrix` at the root)
```rust
pub const MATRIX_RAMP_MS: f64 = 10.0;  pub const MAX_BALANCE: f32 = 100.0;
pub enum ChannelMode { #[default] Stereo, Left, Right, Mono, Swap, Invert }   // SPEC-PLAY-052
pub fn target_matrix(mode: ChannelMode, balance: f32, mono: bool) -> [[f32; 2]; 2]  // pure; [Lout;Rout] = M·[L;R]
pub struct Matrix;  Matrix::new(sample_rate: u32, channels: usize) -> Self   // identity; no allocation
fn set_mode(&mut self, ChannelMode);  fn set_balance(&mut self, f32 /* clamped ±100, NaN ignored */);
fn set_mono_processing(&mut self, bool);                 // SPEC-PLAY-042; all setters rt-critical, ramp 10 ms
fn mode(&self);  fn balance(&self);  fn mono_processing(&self);  fn target(&self) -> [[f32; 2]; 2];
fn mono_source(&self) -> bool;                           // the target sends the same signal to both ears
fn is_ramping(&self) -> bool;  fn mono_now(&self) -> bool;   // mono_now = settled && mono_source: copy channel 0 only then
fn snap(&mut self);            // settle on the target with no ramp; only before any output (the chain calls it until the first process)
fn process(&mut self, interleaved: &mut [f32]);          // whole frames in place; rt-critical
```
- `M = B·Mode`: the mode first, then balance `B = (1−|b|/100)·I + (|b|/100)·M_side` (SPEC-PLAY-051 AC1) blends the resulting ears. Mono processing replaces both rows with their average (the mono mix of what would be heard; `Invert` counts as `Stereo` there, so it is always a sum, never L−R). Rows within 1e-6 are snapped equal, so `mono_source()` outputs are bit-identical per ear.
- Every change crossfades all four coefficients from their current value over 10 ms (cubic Hermite, frame-counted, block-size independent); a change mid-ramp restarts from the current value *and slope*, so retargets every 2 ms do not click. Settled identity and non-stereo input are a bit-exact skip.
- Above two channels mode and balance are ignored (pass-through). Odd trailing samples are left alone.
- `mono_source()`: true for `Left`, `Right`, `Mono`, balance ±100, mono processing, and mono input; false above two channels. It describes the target: right after a switch the ears still crossfade, so the chain copies channel 0 only when `mono_now()` (ramp settled), else it clicks. `Chain` uses it (M4-05): see "Chain effects" below.

## Public API (`lento_dsp::eq`, M4-02; in `Chain` since M4-05)
```rust
pub const BANDS: usize = 10;  pub const BAND_HZ: [f64; 10];  pub const PEAK_Q: f64 = SQRT_2;  pub const STEP_DB: f32 = 0.5;
pub const BAND_RANGE_DB: (f32, f32) = (-12.0, 12.0);  pub const PREAMP_RANGE_DB: (f32, f32) = (-12.0, 6.0);
pub const RAMP_MS: f64 = 20.0;  pub const MAX_BAND_FRACTION: f64 = 0.45;
pub struct Eq;  Eq::new(sample_rate: u32, channels: usize) -> Self      // flat; allocates
fn set_band(&mut self, band: usize, gain_db: f32) -> f32;  fn set_bands(&mut self, &[f32; BANDS]);  // rt-critical
fn set_preamp(&mut self, db: f32) -> f32;  fn set_bypass(&mut self, bool);  fn apply_preset(&mut self, &Preset)  // rt-critical
fn process(&mut self, bufs: &mut [&mut [f32]]);  fn process_interleaved(&mut self, buf: &mut [f32]);  fn reset(&mut self)  // rt-critical; reset zeroes state, keeps gains
fn band(&self, usize) -> f32;  fn bands(&self) -> [f32; BANDS];  fn preamp_db(&self) -> f32;  fn bypass(&self) -> bool;  fn band_enabled(&self, usize) -> bool;
pub struct Preset { pub key: &'static str, pub name: &'static str, pub bands: [f32; BANDS], pub preamp_db: f32 }
pub const PRESETS: [Preset; 6];  pub fn preset(key: &str) -> Option<&'static Preset>   // flat, bass-boost, bass-cut, guitar-presence, vocal-cut, bass-focus
pub fn auto_preamp_db(&[f32; BANDS]) -> f32;  pub fn nearest_band(freq_hz: f64) -> Option<usize>   // log distance; None if <= 0 / non-finite
```
- Preamp, then RBJ biquads (TDF-II, f64 state): low shelf 31.5 Hz and high shelf 16 kHz (S = 1, `BAND_HZ` is the half-gain point), eight peaks at Q = √2. Bands above 0.45 × rate are identity (only below 35.6 kHz rates).
- Setters clamp, round to 0.5 dB, ignore NaN and return the stored value. Each change glides along a raised cosine over 20 ms: gains are sampled every 16 frames (frame grid, not calls: block-size independent), coefficients computed there (one `powf` per moving band) and interpolated per frame. Retargeting mid-ramp starts from the current value.
- Bypass ramps everything to 0 dB and keeps the stored values. Bypassed or all-zero, once the filter tails are below −180 dB, `process` does not touch the samples (bit-exact). A non-finite result resets that channel's state and outputs 0.
- `process` takes up to `channels` slices and the shortest slice's frames; `process_interleaved` takes the EQ's channel count (0 channels: no-op). Channels not passed keep stale state: when a mono path goes back to stereo, `reset()` or crossfade.
- **Deviation from the M4 design note** ("coefficients computed off the audio thread"): they are computed inside `process`, bounded to at most 10 `powf` + 10 `sqrt` per 16 frames (only bands whose ramp moves), no allocation, locks or syscalls. Setters only set ramp targets.

## Invariants and contracts
- `build_live` is THE stretcher of live playback (engine worker) and of the default export (render): keep both on it so export matches playback (SPEC-EXP-001 AC1).
- Build (`RubberBand::new`) and `warm_up` OFF the real-time thread (R3 allocates heavily in its first ~10 blocks), then move to the DSP thread. `warm_up` is a no-op in `Offline` mode.
- After `warm_up`, `process`, `retrieve`, `available`, `latency`, `samples_required`, `speed`, `pitch_cents` are `rt-critical` (no alloc/locks/panics). Tested with `testkit::rt::count_allocs` in `crates/dsp/tests/no_alloc.rs`.
- `process` consumes AT MOST `max_block` frames and returns the count. Loop: feed the rest in later calls and `retrieve` in between. If the block was over-long, `last` does NOT take effect.
- `set_speed`/`set_pitch_cents` are rt-critical only if `live_changes_rt_safe()` (false for `R2Mixed`). When false, build+warm up a new instance off-thread and swap it in.
- `set_speed`/`set_pitch_cents` clamp to `SPEED_RANGE` / +-`MAX_PITCH_CENTS`; non-finite is ignored (current value returned).
- `RubberBand` skips the engine call when the value is unchanged. In `Offline` mode, speed and pitch are fixed once `study` begins (until `reset`/`configure`): later changes are ignored and the current value is returned, so set them before studying.
- `reset` and `configure` allocate: never on the RT thread. Swap in a spare instance reset off-thread (ADR 0001 section 4).
- Real-time alignment: feed `latency().start_pad` frames of silence first, then discard `start_delay` output frames. `Offline` needs no alignment. **`Chain` does this itself**, for every swapped-in instance too.
- Wrong channel count: `process` returns 0, `retrieve` returns 0. `RubberBand` is `Send`, not `Sync`.
- After `process(.., last=true)` further `process` calls are no-ops until `reset`.
- **Chain order:** Source → channel matrix → stretcher → EQ → gap/count-in → volume → limiter. One `Chain` serves live and render (SPEC-EXP-001).
- **Chain effects (M4-05).** The matrix runs on source frames as they enter the history (all lanes hear the same audio); a change applies at the next grid point to frames read after it, so it is heard after the engine's input lead plus latency. The EQ runs on the mixed lane output, on every channel, before the gap stage (count-in clicks are not EQ'd; during a rest it is fed silence; underrun/end silence skips it). Chain bypass also bypasses the EQ (SPEC-PLAY-041) but not the matrix. Flat EQ and identity matrix are bit-exact skips, so neutral still nulls (SPEC-PLAY-021).
- **One-channel engine (SPEC-PLAY-052 AC3).** `swap_stretcher` accepts an instance with 1 channel or the chain's count (same rate and block), a 1-channel one even when the settings want stereo (it is then retired when its priming ends, or follows while dry plays until a full-channel instance arrives). A 1-channel engine is fed the channel mean (exact when the ears are equal). It is crossfaded in only when the matrix is settled (`mono_now`) and the crossfade's source frame minus the engine's start pad is ≥ `mono_from`, the first history frame read after the settled matrix (block-aligned, conservative): frames read before the change or during its 10 ms ramp would give the mean instead of the one signal (`left` would play (L+R)/2 for about one stretcher latency). Until then its priming retries each grid cell, staying aligned; it takes over about when the outgoing stereo engine plays the new mode cleanly (the mode change itself is heard as before). Its output is copied to every channel: half the stretcher work in `left`/`right`/`mono`/balance ±100/mono processing. The chain never builds engines: the owner polls `stretch_channels_pending()` (it looks at the newest instance: pending, priming or playing) and swaps. While a 1-channel engine is audible, a stereo target is **held** (output stays as before, never a mono mix) until a full-channel engine's crossfade ends; a 1-channel engine still priming when the target turns stereo is retired instead. Render (M4-09): swap the 1-channel engine in before the first `process` (applies at once) to match live playback. Before the first `process` the matrix, volume and EQ snap to the settings (no ramp from stereo, 0 dB or flat; M4-08 review), so such an engine plays the one signal from frame 0. A continuous balance or mode drag keeps resetting `mono_from`, so a 1-channel engine waits until the drag stops; the outgoing engine plays meanwhile (bounded by user input, no starvation of audio). `stretcher().config().channels` may be 1.
- **EQ reset:** the EQ always runs on all channels (no stale state after the mono path; after a stereo→mono switch the two channel states converge to within rounding, so ears are equal to ~1e-6, bit-equal only when mono from the start). On a hard seek the engine (M4-08) calls `Chain::reset_effects()` together with the stretcher swap, so a boosted band's tail does not ring into the new position (rt-critical, no allocation).
- **Chain is block-size independent:** engines get whole `max_block` blocks only when they run dry, the source is read in block-aligned requests into a history ring, background work and switch decisions run on an output grid of one `max_block`, ramps and crossfades count frames, and an underrun inserts exactly one block of silence. Same calls at the same output frames → identical output (tested with speed/pitch changes, bypass, a swap and a stall). Requests take effect at the next grid point (≤ one block).
- **Chain `process` never allocates** (tested at speed/pitch extremes, with bypass toggles and a swap). `Rendered.frames < requested` only when `ended`; `starved` counts underrun silence (one block per stall; the playhead holds). An engine that reports output but delivers none is an underrun. Non-finite input samples become 0.
- **Live speed/pitch:** passed to the engine at once if `live_changes_rt_safe()`; otherwise only stored, never sent from `process`, and `stretch_change_pending()` turns true. Then build + warm a new instance with `chain.speed()`/`chain.pitch()` off-thread and `swap_stretcher` it.
- **Lanes and switches:** a stretch lane, a second engine lane (swap) and a dry lane read the history and stamp frames with source positions. A swap primes the fresh engine in the background (a bounded credit per grid cell, ≈ half the steady work) toward the playhead predicted for its scheduled cell, then crossfades once it is aligned. Crossfade: 15 ms raised cosine, gains compensated for the lanes' measured correlation (equal gain for coherent lanes, no swell or dip; ±0.4 dB measured on every switch). Measured playhead spread: swap 10 ms, bypass toggles 13 ms; no repeats, no clicks. Worst engine work per `process` call through switches ≤ 1.75 × steady (0.2×/1.0×/2.0× tested by frame counting).
- **Bypass and neutral settings** (100 %, 0 c held for `NEUTRAL_HOLD_MS`; any other value leaves at once) play the dry lane: R3 is not transparent at neutral (≈ −37 dBFS null), so the chain switches to dry to meet SPEC-PLAY-021 AC1. While dry plays, an RT-safe engine *follows* it at 1.0×/0 c (≈ steady work), so leaving dry is an immediate crossfade; the engine gets the user's speed/pitch when the crossfade ends and glides there. Non-RT-safe engines are re-primed in the background first. Bypass keeps volume and limiter and never changes stored speed/pitch. Requested before the first output frame, a switch applies at once.
- **Limiter:** on by default; volume up to +12 dB relies on it (SPEC-PLAY-050 AC1, DSP-030 AC1 tested with +12 dB EQ and volume); linked channels; below −1 dBFS the signal passes bit-exact (only delayed). Off: gain 1 and a hard clamp to ±1.0 (SPEC-DSP-031). End of stream flushes its delay with silence before `ended`.

## Gotchas
- `R2Mixed` is for internal comparison only (not user-selectable); R2 speed changes allocate. Quality → engine: the policy is the one line in `lento_types::Quality::engine()`; use `RubberBandEngine::for_quality(q)`.
- `channels` must be `1..=8`; `sample_rate` and `max_block` must be > 0 (`InvalidConfig`).
- `swap_stretcher` is `#[must_use]`: a newer swap replaces one not started yet (the replaced one is retired); `Mismatch` retires the instance; only `RetireFull(s)` hands it back (send it off-thread, never drop on the RT thread). While dry plays, a swap replaces the idle engine and primes it to follow. A swap takes effect after its background priming (≈ 0.1–0.2 s at 48 kHz). Drain `take_retired()` regularly and drop OFF the RT thread.
- History: `HISTORY_SECONDS` of source at the chain rate (at least `HISTORY_FRAMES`); a `debug_assert!` checks every read (192 kHz at 20% tested). The furthest look-ahead is re-priming a non-RT-safe engine at low speed (~0.8 s).
- Offline (studied) engines: swaps and leaving bypass mid-render are not supported (no pad to prime with).
- Position reporting: `source_position()` plus `latency_frames()` (4 ms) of chain delay plus output latency (SPEC-PLAY-012). During speed changes it can be off by about one engine latency × the change (not cumulative).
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

### `loudness` (M4-24; SPEC-DSP-040)
`integrated_lufs(&[f32] interleaved, channels, rate) -> Option<f64>` (BS.1770 K-weighting computed per rate, 400 ms blocks at 75 % overlap, -70 LUFS and -10 LU gates; all channels weigh 1; `None` for silence or under 400 ms), `gain_to_target_db(.., target)`, `TARGET_LUFS` = -16. Offline only: allocates, never call from an audio thread. EBU 1 kHz stereo -23 dBFS reads -23 LUFS within 0.1 LU at 44.1/48/96 kHz.
