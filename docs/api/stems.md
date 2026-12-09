# lento-stems
Stem separation plumbing for SPEC-DSP-041: named stem list, separator trait, background job, FLAC cache. No model code. Package `lento-stems`.

## Summary
- `Stems`: ordered list of `Stem { name: StemName, pcm: StemAudio }`, all with the same rate, channel count and length (checked by `Stems::new`). Never a fixed count: no code may assume four.
- `StemSeparator` (object-safe, `Send`): `model_id()`, `stem_names()`, `stem_set()`, `separate(&Pcm, progress: &dyn Fn(f32), cancel: &AtomicBool) -> Result<Stems, StemError>`. The input `Pcm` must be fully decoded.
- `FakeSeparator::new(n)`: round-robin frame split into `stem1..stemN`, sums exactly to the input; `with_chunk_delay` for job tests.
- `SeparationJob::spawn(Box<dyn StemSeparator>, Pcm, Option<(StemCache, StemKey)>)`: own thread; `progress()`, `updates()`, `cancel()`, `is_finished()`, `join() -> Result<JobResult, StemError>`. Cancel gives `Err(Cancelled)` and leaves no cache files.
- `StemCache::{at(root), default_location(), store, load, dir}` with `StemKey::new(fast_id, model)` and `.resplit(parent_stem, model)`. Layout `<root>/<fast_id>/<model>/<stem>.flac`; a re-split is `<root>/<fast_id>/<model>/<parent stem>/<model2>/`.
<<<<<<< HEAD
- `ExternalSeparator` (desktop only): runs the user's `demucs` or `audio-separator` CLI as a subprocess; see `## External backends`.
- Depends on: lento-decode (reads the FLAC back), flacenc. Not on lento-session: the caller passes the fast_id string.
||||||| e830b83
- Depends on: lento-decode (reads the FLAC back), flacenc. Not on lento-session: the caller passes the fast_id string.
=======
- `ModelStore::{at, default_location, path_if_present(id), download(id, progress, cancel)}`, manifest `MODELS` / `model(id)` / `default_model()` (`DEFAULT_MODEL_ID = "htdemucs"`): on-demand model download with SHA-256 check (`## Models`). Stem names come from `ModelInfo::stem_names`.
- Depends on: lento-decode (reads the FLAC back), flacenc, ureq (rustls + ring) and sha2 (download). Not on lento-session: the caller passes the fast_id string.
>>>>>>> agent/m5-12-model-download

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

<<<<<<< HEAD
## External backends
Desktop only (`cfg(not(any(target_os = "ios", target_os = "android")))`).
- `ExternalSeparator::new(ExternalTool::{Demucs, AudioSeparator}, model)` finds `demucs` / `audio-separator` on `PATH` (`with_search_path` takes an explicit path, used by tests); missing tool gives `StemError::Model("... not found on PATH ...")`.
- `separate` writes the input as a temp 32-bit float WAV, runs the tool (`demucs -n <model> -o <out> in.wav`; `audio-separator in.wav --output_dir <out> -m <model>`), reads every audio file under `<out>` back through lento-decode, and removes the temp dir (also on cancel/error).
- Stem names: file stem (`bass.wav` is "bass"); for audio-separator the first `(Word)` in the file name, lower-cased. Whatever files appear are the stems, sorted by name. `stem_names()` is empty (unknown before a run).
- Output rate or channels differing from the input, or a length off by more than 16 frames, is an error; a smaller difference is trimmed or zero-padded.
- Progress: `NN%` parsed from stderr (tqdm `\r` redraws), scaled to 0.99; the last value is re-reported every second while the tool is silent; 1.0 at the end. Cancel kills the child within ~50 ms.
||||||| e830b83
=======
## Models
- `ModelInfo { id, stem_names, url, size, sha256, licence }`; `MODELS` holds `htdemucs` (default) and `htdemucs_ft`; list in `docs/legal/MODELS.md`.
- `ModelStore::at(dir)` / `default_location()` (`$XDG_DATA_HOME/lento/models`, else `$HOME/.local/share/lento/models`). File is `<id>.onnx`.
- `path_if_present(id)` returns the path only when size and SHA-256 match. The verified hash is cached in `<id>.onnx.sha256ok` (hash, size, mtime); a changed size or mtime re-hashes.
- `download(id, &progress, &cancel)` streams to `<id>.onnx.part`, hashing as it goes, then renames. Progress `0..=1` about every 250 ms; cancel is polled per 64 KiB chunk and gives `Cancelled`; every failure removes the `.part` file. Errors: `StemError::{Download, Checksum, UnknownModel}`. `download_from(info, url, ..)` is the same with an explicit URL (tests use a local server).
- Gotchas: blocking (call from a job thread); cancel is polled between reads, so a stalled connection notices it only when the body budget (60 s + size at 64 KiB/s, a whole-body limit in ureq, not per read) runs out; each download uses its own `.part` file; the TLS provider is ring (no aws-lc-rs).
>>>>>>> agent/m5-12-model-download
