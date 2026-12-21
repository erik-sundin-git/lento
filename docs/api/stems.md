# lento-stems
Stem separation plumbing for SPEC-DSP-041: named stem list, separator trait, background job, FLAC cache. No model code. Package `lento-stems`.

## Summary
- `Stems`: ordered list of `Stem { name: StemName, pcm: StemAudio }`, all with the same rate, channel count and length (checked by `Stems::new`). Never a fixed count: no code may assume four.
- `StemSeparator` (object-safe, `Send`): `model_id()`, `stem_names()`, `stem_set()`, `separate(&Pcm, progress: &dyn Fn(f32), cancel: &AtomicBool) -> Result<Stems, StemError>`. The input `Pcm` must be fully decoded.
- `FakeSeparator::new(n)`: round-robin frame split into `stem1..stemN`, sums exactly to the input; `with_chunk_delay` for job tests.
- `SeparationJob::spawn(Box<dyn StemSeparator>, Pcm, Option<(StemCache, StemKey)>)`: own thread; `progress()`, `updates()`, `cancel()`, `is_finished()`, `join() -> Result<JobResult, StemError>`. Cancel gives `Err(Cancelled)` and leaves no cache files.
- `StemCache::{at(root), default_location(), store, load, dir, models(fast_id), load_model(fast_id, model)}` (`models` lists the completed model dirs of a song, any name, sorted) with `StemKey::new(fast_id, model)` and `.resplit(parent_stem, model)`. Layout `<root>/<fast_id>/<model>/<stem>.flac`; a re-split is `<root>/<fast_id>/<model>/<parent stem>/<model2>/`. Nested stems (M7-03, ADR 0011): `resplits(key)` lists the completed `(parent stem, model)` pairs, `load_nested(key)` loads the split with its re-splits nested after each parent as `<parent>/<child>` (first model by name per parent; mismatched ones skipped; recursive), `remove(key)` deletes a split with its re-splits, and `store` on a split drops its old re-splits. `Stems::with_children(parent, children)` nests a second pass (replacing earlier `<parent>/...` stems); `StemAudio::to_pcm()` makes a parent stem the input of a second pass; `FakeSeparator::nested(n)` yields `child1..childN` (model `fake-nested`).
- `ExternalSeparator` (desktop only): runs the user's `demucs` or `audio-separator` CLI as a subprocess; see `## External backends`.
- `ModelStore::{at, default_location, path_if_present(id), download(id, progress, cancel)}`, manifest `MODELS` / `model(id)` / `default_model()` (`DEFAULT_MODEL_ID = "htdemucs"`): on-demand model download with SHA-256 check (`## Models`). Stem names come from `ModelInfo::stem_names`.
- `OnnxSeparator` works at any source rate (resamples to 44.1 kHz and back with `lento_dsp::resample`; depends on `lento-dsp`). `OnnxSeparator` (feature `onnx`, default on): built-in HTDemucs through `ort` on the system onnxruntime (ADR 0008); see `## ONNX backend`. `chunk::separate_chunked` is the model-independent segment/overlap-add core. A backend that cannot run gives `StemError::Unavailable` ("stem separation unavailable: …").
- Depends on: lento-decode (reads the FLAC back), flacenc, ureq (rustls + ring), sha2 (download) and, with `onnx`, `ort` =2.0.0-rc.15 (`load-dynamic`, `api-24`: onnxruntime ≥ 1.24 at run time). Not on lento-session: the caller passes the fast_id string.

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

## External backends
Desktop only (`cfg(not(any(target_os = "ios", target_os = "android")))`).
- `ExternalSeparator::new(ExternalTool::{Demucs, AudioSeparator}, model)` finds `demucs` / `audio-separator` on `PATH` (`with_search_path` takes an explicit path, used by tests); missing tool gives `StemError::Model("... not found on PATH ...")`.
- `separate` writes the input as a temp 32-bit float WAV, runs the tool (`demucs -n <model> -o <out> in.wav`; `audio-separator in.wav --output_dir <out> -m <model>`), reads every audio file under `<out>` back through lento-decode, and removes the temp dir (also on cancel/error).
- Stem names: file stem (`bass.wav` is "bass"); for audio-separator the first `(Word)` in the file name, lower-cased. Whatever files appear are the stems, sorted by name. `stem_names()` is empty (unknown before a run).
- Output rate or channels differing from the input, or a length off by more than 16 frames, is an error; a smaller difference is trimmed or zero-padded.
- Progress: `NN%` parsed from stderr (tqdm `\r` redraws), scaled to 0.99; the last value is re-reported every second while the tool is silent; 1.0 at the end. Cancel kills the child within ~50 ms.
## Models
- `ModelInfo { id, stem_names, url, size, sha256, licence }`; `MODELS` holds `htdemucs` (default) and `htdemucs_ft`; list in `docs/legal/MODELS.md`.
- `ModelStore::at(dir)` / `default_location()` (`$XDG_DATA_HOME/lento/models`, else `$HOME/.local/share/lento/models`). File is `<id>.onnx`.
- `path_if_present(id)` returns the path only when size and SHA-256 match. The verified hash is cached in `<id>.onnx.sha256ok` (hash, size, mtime); a changed size or mtime re-hashes.
- `download(id, &progress, &cancel)` streams to `<id>.onnx.part`, hashing as it goes, then renames. Progress `0..=1` about every 250 ms; cancel is polled per 64 KiB chunk and gives `Cancelled`; every failure removes the `.part` file. Errors: `StemError::{Download, Checksum, UnknownModel}`. `download_from(info, url, ..)` is the same with an explicit URL (tests use a local server).
- Gotchas: blocking (call from a job thread); cancel is polled between reads, so a stalled connection notices it only when the body budget (60 s + size at 64 KiB/s, a whole-body limit in ureq, not per read) runs out; each download uses its own `.part` file; the TLS provider is ring (no aws-lc-rs).
## ONNX backend
- Memory: whole-track buffers. A 10-min stereo song at 44.1 kHz peaks near 690 MB (caller Pcm + interleaved copy + 4 stems + weight sum; other rates add one resampled input, freed before the stems are converted back one at a time) plus the ONNX Runtime working set; about 900 MB with 6 sources. A panic inside ort is caught and reported as `StemError::Model`.
Feature `onnx` (default; off = no `ort` in the build, e.g. for a mobile build without it).
- `OnnxSeparator::new(&'static ModelInfo, model_path)` uses `default_library_path()` (`$ORT_DYLIB_PATH`, else `libonnxruntime.so` from the loader path; the flake dev shell and the Nix package wrapper set it) and `DEFAULT_THREADS` (4) intra-op threads; `with_library(lib, info, model_path, threads)` is explicit. Session: no memory pattern, graph optimisation level 1.
- Errors at construction are `StemError::Unavailable`: model file missing (checked first, no library needed), library missing or older than 1.24, graph not loadable. Never a panic. The library loads once per process: after one success, later `lib` paths are ignored.
- `separate`: any source rate. The model runs at 44.1 kHz (`MODEL_RATE`): other rates are resampled in with `lento_dsp::resample` and each stem back to the source rate, exactly the source's frame count (end padded or trimmed); cancel is checked between stems. Mono is fed as two equal channels, each stem mixed back to mono; > 2 channels is an error. Stem names and count come from `ModelInfo::stem_names`; the output shape `[1, S, 2, N]` is checked against it.
- Progress and cancel: each segment (7.8 s, `chunk::HTDEMUCS_SEGMENT`) runs on a scoped helper thread; the caller reports interpolated progress and polls `cancel` every 250 ms, and on cancel calls `RunOptions::terminate`, which stops the graph between nodes. Cancel latency is therefore ~250 ms plus the running graph node, not one segment (about 4 s for htdemucs, 18 s for ft on a 4-core CPU); measured 74 and 684 ms on the vps, so a long node can approach 1 s. Progress gaps measured ≤ 0.5 s.
- `chunk`: `separate_chunked(mix, channels, sources, segment, overlap, progress, cancel, model)` normalises by the whole track's mono mean/std (n − 1), feeds zero-padded planar `[channels][segment]` buffers, expects planar `[sources][channels][segment]`, overlap-adds with `triangular_weights` (as demucs `apply_model`), divides by the weight sum and denormalises as `x * std + mean / sources` (so the stems sum to the input; demucs adds the whole mean to every stem). `segment_starts`: stride `(1 − overlap) · segment`, the last segment reaches the end, at least one segment. Generic over channel and source count.
- `ort` allows one ONNX Runtime environment per process, ever: it is built once (first success) and shared by all separators.
- Gotchas: memory is `sources × input` f32 plus the input (a 4-minute stereo song: ~340 MB for four stems, plus the model's own ~1 GB). The ignored tests `onnx::real_htdemucs_*` need `LENTO_STEMS_MODEL=/path/htdemucs.onnx`.
