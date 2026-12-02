# `lento-analysis` context pack

Offline analysis over sample slices. No dependencies, no I/O, no threads; usable by any front end.
`PeakPyramid` is lock-free: one thread fills it while others read it.

## Summary
Waveform min/max peaks over sample slices; no I/O, no threads, no dependencies.
- `Peaks::compute(interleaved, channels, bins)`: (min, max) per bin; `.bins()`, `.len()`, `.resample(width)` to the draw width.
- `PeakPyramid::new(channels, total_frames_hint)`: progressive multi-level peaks for a growing song; `.fill(start_frame, interleaved)` (one writer), `.columns(start, end, width, out)` (any thread, no alloc, no locks), `.valid_frames()`.
- Compute once at fine resolution (about 2,000 bins), then `resample`; merging keeps lone peaks.
- A pyramid bucket is two `i16` in one `AtomicU32` (never torn); rounding is outwards, error <= 1/32767.
- `fill` rejects a chunk that starts past `valid_frames` (returns 0) and drops frames past the capacity hint: a short return means the hint was low, so rebuild.
- Columns at or past `valid_frames` are `(0.0, 0.0)`; below 64 frames per pixel read raw PCM instead.
- Non-finite samples count as 0 (pyramid: NaN 0, +-inf clips). Tempo and key analysis are not here.
- Positions are song frames, not seconds; empty input gives an empty `Peaks`.
- Depends on: nothing. Used by: `lento-engine` (re-exports `Peaks`, `PeakPyramid`) and `lento-control` (`WaveSource`); front ends never depend on it directly.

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
```

## Invariants and gotchas

- Bins tile the signal exactly (integer bounds); the extreme of any channel is kept.
- Fewer frames than bins gives one bin per frame. Empty input, 0 channels or 0 bins give an empty `Peaks`.
- `resample` merges with min/max, so a lone peak is never lost. Compute once at a fine resolution
  (about 2,000 bins), then `resample` to the draw width.
- Non-finite samples count as 0.
- Tempo and key analysis are not here yet.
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
