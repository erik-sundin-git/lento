<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# ADR 0008: Stem separation with HTDemucs ONNX graphs through `ort`

- Status: Accepted (owner, 2026-12-05: `ort` + onnxruntime, model licence; 2026-12-07: htdemucs default). 2026-12-07: `ureq` + `sha2` for the model download.
- Date: 2026-12-05

## Context

M5 adds a built-in four-stem splitter (vocals, drums, bass, other; `PLAN.md` M5, `docs/research/stems.md`). It is a background job per song, never real time. The spike M5-03 (`docs/research/stems-onnx-spike.md`, code in `spikes/stems-ort/`) tested the plan "HTDemucs ONNX graphs run by `ort` with `load-dynamic`".

## Decision

- New dependency `ort` 2.0.0-rc.15 (MIT OR Apache-2.0), `default-features = false`, features `load-dynamic`, `std`, `api-24`; pinned exactly (release candidate). No ONNX Runtime binaries are downloaded at build time.
- onnxruntime (MIT) is a **system library**: nixpkgs `onnxruntime` in the flake and the Nix package (`ORT_DYLIB_PATH` set in the wrapper), a Flatpak module for the runtime, and a documented search path for other installs. If it is missing, the splitter reports "stem separation unavailable" and everything else works.
- Models come from the third-party MIT-labelled conversions, downloaded on demand and checked by SHA-256 (hashes in the research note; list in `docs/legal/MODELS.md`). Never bundled.
  - `htdemucs.onnx` (304 MB) and `htdemucs_ft.onnx` (811 MB, bag of 4 fused) from `smank/htdemucs-onnx`.
  - STFT and iSTFT are inside the graph, so our code is only chunking (7.8 s segments, 25 % overlap, triangular weights), normalisation and overlap-add (the spike does it in about 100 lines).
- Output order is read from the model manifest, not hard-coded to four (M5 owner rule: a list of named stems).
- Default model: **htdemucs**, with htdemucs_ft as the "best quality, slow" option (owner, 2026-12-07; the research note had ft as the default).
- Session options: no memory pattern, graph optimisation level 1, 4 intra-op threads by default (spike: faster and 35 % less RAM than the defaults).

## Alternatives

| Option | For | Against |
|---|---|---|
| External `demucs` / `audio-separator` CLI | No native dependency, any model | User must install Python; stays as the optional external backend in PLAN.md |
| `demucs-rs` (Burn, Apache-2.0) | Pure Rust, 6 stems | Young project, GPU-first, CPU speed unknown; revisit if onnxruntime packaging hurts |
| `candle` (Apache-2.0/MIT) | Pure Rust | We would port HTDemucs ourselves (STFT, transformer); large effort |
| `demucs.cpp` (MIT) | Small C++ dependency | C++ FFI, hand-maintained port |
| `stem-splitter-core` crate | Ready made | Own model download, writes WAV files, 4 stems only, brings its own `ort` setup |

## Measurements (30 s synthetic clip, 4 threads; details and caveats in the research note)

| Machine | Model | s per audio minute | Peak RSS |
|---|---|---|---|
| vps EPYC 4 cores, ort 1.27.1 | htdemucs, tuned options | 45 | 1.1 GB |
| vps | htdemucs_ft, tuned options | 183 | 5.7 GB |
| vps | htdemucs / ft, default options | 65 / 277 | 1.7 / 7.2 GB |

The host (i7-8650U, ort 1.24.4) was at load average 21 to 25 during the runs, so its timings (about 175 to 190 s per minute for htdemucs) are void. Stems sum to the input at -27.9 dB (htdemucs) and -17.5 dB (ft) on the synthetic clip; no quality claim.

## Model download (approved by the owner, 2026-12-07)

Downloading and checking models needs an HTTP client and SHA-256, neither in `Cargo.lock`. Decision: `ureq` (MIT OR Apache-2.0, rustls, blocking, small) and `sha2` (MIT OR Apache-2.0, RustCrypto). Alternative without new crates: run the system `curl` and hash in a subprocess (not portable to Windows or mobile).

## Consequences

- A 4-minute song takes about 3 min (htdemucs) or 12 min (ft) on a 4-core server CPU: **4 to 10x slower than PLAN.md assumes** (0.2 to 0.4x from an M4 Pro). The job needs progress, cancel and a clear time estimate; the exit criterion of M5 still holds but ft cannot be the default on weak machines. Possible speed-ups to test in M5: fp16 weights, 10 % overlap, one sub-model at a time for ft (also fixes RAM), GPU execution providers.
- ft needs 5.7 to 7.2 GB RAM as one graph; ship it only with the one-sub-model-at-a-time path or a RAM check.
- `crates/stems` (or `analysis`) gets the only `ort` use; `dsp`, `engine` and the frontends stay free of it (rules of CLAUDE.md). The audio thread never calls it.
- onnxruntime is GPL-compatible (MIT) and `ort` is dual MIT/Apache-2.0: `cargo deny` needs no new exception. The model weights stay under the disputed-MIT note of `docs/research/stems.md`, needing `docs/legal/MODELS.md` and owner review.
- Mobile: onnxruntime exists for iOS/Android, so this path stays open; Rubber Band is unaffected.
- Risks: `ort` is a release candidate and the third-party conversion repos can disappear or change. Mitigation: pin the hashes, mirror the files if the owner agrees, and keep the `StemSeparator` trait so the backend can be swapped (Mixxx fork export recipe as the fallback).

## Evidence

`docs/research/stems-onnx-spike.md`; `spikes/stems-ort/` (`./run.sh` reproduces the runs); vps runs `m5-03` and `m5-03b`.
