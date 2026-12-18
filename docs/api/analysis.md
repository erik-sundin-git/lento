# `lento-analysis` context pack

Offline analysis over sample slices. Only dependency `rustfft`; no I/O, no threads; usable by any front end.
`PeakPyramid` is lock-free: one thread fills it while others read it.

## Summary
Waveform min/max peaks, and tempo/beat/downbeat/key detection over sample slices; no I/O, no threads; depends only on `rustfft`.
- `analyze(samples, channels, rate, &Config, &mut progress) -> Result<Analysis, Cancelled>`: pure, deterministic, any rate (computed at the native rate, window sizes in seconds); allocates, so run it on a worker thread, never real-time. `progress(0..1)` returning `false` cancels.
- `Analysis { algo_version, tempo: Option<Tempo { bpm, first_beat_s, confidence }>, beats: Vec<f64>, downbeat_s: Option<f64>, beats_per_bar, key: Option<Key { tonic, mode, confidence }> }`; times are seconds of the original song. Cache it keyed by `ALGO_VERSION`.
- Silence, < ~3 periods of audio or no pulse give `tempo: None`, no beats; key `None` without tonal peaks or when `Config::detect_key` is off. Noise gives low confidences, not `None`.
- No conversion to `lento_types::TempoGrid` here (no `types` dependency): the caller builds `TempoGrid::new(t.bpm, Time::from_secs(downbeat_s.unwrap_or(t.first_beat_s)), beats_per_bar)`.
- `Peaks::compute(interleaved, channels, bins)`: (min, max) per bin; `.bins()`, `.len()`, `.resample(width)` to the draw width.
- `PeakPyramid::new(channels, total_frames_hint)`: progressive multi-level peaks for a growing song; `.fill(start_frame, interleaved)` (one writer), `.columns(start, end, width, out)` (any thread, no alloc, no locks), `.valid_frames()`.
- Compute once at fine resolution (about 2,000 bins), then `resample`; merging keeps lone peaks.
- A pyramid bucket is two `i16` in one `AtomicU32` (never torn); rounding is outwards, error <= 1/32767.
- `fill` rejects a chunk that starts past `valid_frames` (returns 0) and drops frames past the capacity hint: a short return means the hint was low, so rebuild.
- Columns at or past `valid_frames` are `(0.0, 0.0)`; below 64 frames per pixel read raw PCM instead.
- Non-finite samples count as 0 (pyramid: NaN 0, +-inf clips).
- Positions are song frames, not seconds; empty input gives an empty `Peaks`.
- Depends on: `rustfft`. Used by: `lento-engine` (re-exports `Peaks`, `PeakPyramid`) and `lento-control` (`WaveSource`); front ends never depend on it directly.

## Public API

```rust
Peaks::compute(interleaved: &[f32], channels: usize, bins: usize) -> Peaks
peaks.bins() -> &[(f32, f32)]      // (min, max) per bin
peaks.len() / peaks.is_empty()
peaks.resample(width: usize) -> Peaks   // merge or repeat bins to exactly `width` columns

// Progressive waveform pyramid (ADR 0004 §2). Consts BASE_FRAMES = 64, FACTOR = 4, TOP_BUCKETS = 1024.
PeakPyramid::new(channels: usize, total_frames_hint: u64) -> PeakPyramid  // allocates all levels
py.fill(start_frame: u64, interleaved: &[f32]) -> u64   // single writer; frames stored; publishes valid_frames (Release)
py.columns(start_frame: u64, end_frame: u64, width: usize, out: &mut [(f32, f32)]) -> usize
                                                        // any thread; returns filled leading columns
py.levels() / py.valid_frames() / py.capacity_frames() / py.channels() / py.memory_bytes()
PeakPyramid::bucket_frames(level: usize) -> u64        // 64 * 4^level

// Tempo, beats, downbeat, key (M7-06).
pub const ALGO_VERSION: u32;                           // bump on any result-changing change
Config { bpm_min: f64 /*60*/, bpm_max: f64 /*200*/, detect_key: bool /*true*/,
         beats_per_bar: Option<u8> /*None = detect 3 or 4*/ }   // Default
analyze(samples: &[f32], channels: usize, sample_rate: u32, cfg: &Config,
        progress: &mut dyn FnMut(f32) -> bool) -> Result<Analysis, Cancelled>
Analysis { algo_version: u32, tempo: Option<Tempo>, beats: Vec<f64>, downbeat_s: Option<f64>,
           beats_per_bar: u8, key: Option<Key> }
Tempo { bpm: f64, first_beat_s: f64, confidence: f32 }
Key { tonic: u8 /*0 = C*/, mode: Mode /*Major | Minor*/, confidence: f32 }; key.name() -> "F# major"
Cancelled                                              // Error + Display
```

## Invariants and gotchas

- Bins tile the signal exactly (integer bounds); the extreme of any channel is kept.
- Fewer frames than bins gives one bin per frame. Empty input, 0 channels or 0 bins give an empty `Peaks`.
- `resample` merges with min/max, so a lone peak is never lost. Compute once at a fine resolution
  (about 2,000 bins), then `resample` to the draw width.
- Non-finite samples count as 0.
- `resample(0)` (and any call on an empty overview) returns an empty `Peaks`. Bin bounds use 64-bit products, so 32-bit targets don't overflow.
- Front ends get `Peaks` through the `lento-engine` re-export (owner-approved 2026-11-13), never by depending on this crate.

### `PeakPyramid`

- A bucket is `(min, max)` over all channels as two `i16` in one `AtomicU32` (never torn).
  Quantisation rounds outwards (min down, max up), so a column always contains the true range;
  values come back as `i16 / 32767`, error ≤ 1/32767.
- Levels: 64 frames per bucket at level 0, ×4 per level, top level ≤ 1024 buckets; total memory
  ≤ 1.4× level 0 (about 1.8 MB for 10 minutes at 48 kHz, any channel count).
- `fill` takes contiguous chunks of any length and alignment. A chunk starting past `valid_frames`
  (a gap) is rejected (returns 0). Frames past the capacity hint are dropped: a return below the
  chunk's frame count means the hint was low (e.g. a VBR estimate), so rebuild with the real length
  or pass an upper bound. Refilling merges. NaN counts as 0, ±inf clips to ±1.
- `columns`: column `i` is `[start + i·span/width, start + (i+1)·span/width)` (integer edges, no
  swimming). Each column is exactly the min/max of the level-0 buckets it touches (64-frame
  resolution at the edges, coarser buckets in the middle). Columns at or past `valid_frames` are
  `(0.0, 0.0)` and come after the returned count. Writes only `out[..width.min(out.len())]`.
  No allocation, no locks. Below 64 frames per pixel the GUI should read raw PCM instead.
- Budget: ≤ 0.2 ms p99 at 1920 px (`cargo xtask bench-check`, quiet machine).

### `analyze` (M7-06, design in `docs/research/beat-key-analysis.md`)

- Pipeline: mono mix → log-mel (40 bands) spectral flux with a frequency max filter and a 2-frame
  lag (Superflux), 1 s mean removed, unit RMS (window ≈ 46 ms, hop ≈ 11.6 ms at any rate) →
  autocorrelation tempo with a log-lag prior (120 BPM, 1.4 octaves) and an octave check (the
  half-lag peak wins at ≥ 0.8 of the best) → Ellis DP beat tracker (tightness 100), silent ends
  trimmed, beats snapped ±20 ms with sub-frame interpolation → least-squares constant-tempo line
  (`bpm`, `first_beat_s`) → bar phase from beat-synchronous onset, low-band (< 200 Hz) and
  spectral-change features; 3/4 only when its phase contrast beats 4/4 by 5 % → key from tuned
  peak chroma (55 Hz..2 kHz, ≈ 370 ms frames) against Krumhansl-Kessler profiles.
- `beats` follow the audio; the grid comes from `Tempo` (constant BPM). `first_beat_s` may be a
  little below 0 on weak material. `downbeat_s` is one of `beats`.
- Confidences: tempo = autocorrelation peak × constant-tempo fit; key = correlation × margin over
  the runner-up (relative major/minor near ties give low confidence even when right).
- Measured (generated signals): clicks 70/100/128/174 BPM within 0.001 %, beat F 1.0 (±70 ms);
  4-minute stereo 44.1 kHz in 0.36 s release (`cargo xtask bench-check`). `lento-analysis` builds
  at opt-level 2 in dev (tests are ~20× slower at 0).
