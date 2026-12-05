# lento-stems
Stem separation plumbing for SPEC-DSP-041: named stem list, separator trait, background job, FLAC cache. No model code. Package `lento-stems`.

## Summary
- `Stems`: ordered list of `Stem { name: StemName, pcm: StemAudio }`, all with the same rate, channel count and length (checked by `Stems::new`). Never a fixed count: no code may assume four.
- `StemSeparator` (object-safe, `Send`): `model_id()`, `stem_names()`, `stem_set()`, `separate(&Pcm, progress: &dyn Fn(f32), cancel: &AtomicBool) -> Result<Stems, StemError>`. The input `Pcm` must be fully decoded.
- `FakeSeparator::new(n)`: round-robin frame split into `stem1..stemN`, sums exactly to the input; `with_chunk_delay` for job tests.
- `SeparationJob::spawn(Box<dyn StemSeparator>, Pcm, Option<(StemCache, StemKey)>)`: own thread; `progress()`, `updates()`, `cancel()`, `is_finished()`, `join() -> Result<JobResult, StemError>`. Cancel gives `Err(Cancelled)` and leaves no cache files.
- `StemCache::{at(root), default_location(), store, load, dir}` with `StemKey::new(fast_id, model)` and `.resplit(parent_stem, model)`. Layout `<root>/<fast_id>/<model>/<stem>.flac`; a re-split is `<root>/<fast_id>/<model>/<parent stem>/<model2>/`.
- Depends on: lento-decode (reads the FLAC back), flacenc. Not on lento-session: the caller passes the fast_id string.

## Invariants
- Stems are 16-bit FLAC in the cache; the round trip is within 1 LSB of 16-bit. Samples scale by 32768.
- Writes are atomic: temp file, rename, then the `.complete` marker (lists stem names in order) last. `load` returns `None` when the marker or any file is missing or unreadable; the caller re-splits. A cancelled or failed `store` removes what it wrote.
- Path segments (fast_id, model, stem names) must be non-empty, not start with `.`, and contain no `/`, `\` or NUL; otherwise `StemError::InvalidName`.
- A cache write failure in a job does not lose the stems: see `JobResult::cache_error`.
- Separators report progress and poll `cancel` per chunk; the job's contract is progress at least once a second and cancel within 1 s.
- No desktop-only assumptions in the types or trait (mobile later); the cache path helper is the only env-dependent part.

## Gotchas
- `lento-decode` refuses files under 0.25 s, so `load` returns `None` for stems that short.
- Single-threaded FLAC encode (deterministic), same STREAMINFO fix as `lento-render`.
