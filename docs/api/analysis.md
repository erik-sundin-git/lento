# `slowdown-analysis` context pack

Offline analysis over sample slices. No dependencies, no I/O, no threads; usable by any front end.

## Public API

```rust
Peaks::compute(interleaved: &[f32], channels: usize, bins: usize) -> Peaks
peaks.bins() -> &[(f32, f32)]      // (min, max) per bin
peaks.len() / peaks.is_empty()
peaks.resample(width: usize) -> Peaks   // merge or repeat bins to exactly `width` columns
```

## Invariants and gotchas

- Bins tile the signal exactly (integer bounds); the extreme of any channel is kept.
- Fewer frames than bins gives one bin per frame. Empty input, 0 channels or 0 bins give an empty `Peaks`.
- `resample` merges with min/max, so a lone peak is never lost. Compute once at a fine resolution
  (about 2,000 bins), then `resample` to the draw width.
- Non-finite samples count as 0.
- Tempo and key analysis are not here yet.
- `resample(0)` (and any call on an empty overview) returns an empty `Peaks`. Bin bounds use 64-bit products, so 32-bit targets don't overflow.
- Front ends get `Peaks` through the `slowdown-engine` re-export (owner-approved 2026-11-13), never by depending on this crate.
