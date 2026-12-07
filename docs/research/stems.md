# Built-in stem splitter: existing projects we can plug in

Goal: split a song into instrument stems (vocals, drums, bass, other, and ideally guitar and piano) and mix between them while practising. Each stem gets its own gain, mute and solo, and the result still goes through slow-down, pitch, loops and EQ.

Researched 2026-11-09. Licence facts come from the project pages; check each project's LICENSE file before adding the dependency (the dependency-approval rule in CLAUDE.md).

## Candidates

| Project | What it is | Licence (code) | Models / stems | Runs on | Fit |
|---|---|---|---|---|---|
| **[stem-splitter-core](https://docs.rs/crate/stem-splitter-core/1.2.0)** | Rust library on ONNX Runtime (`ort`). Its API is `split_file()` with progress callbacks; models are downloaded and cached (SHA-256 checked). | MIT / Apache-2.0 | HTDemucs, **4 stems only** (6-stem is on its roadmap). ~209 MB model. | CPU; CUDA / CoreML / DirectML / oneDNN | Quickest to integrate, but only 4 stems and writes WAV files rather than buffers. |
| **[demucs-rs](https://github.com/nikhilunni/demucs-rs)** | A native Rust re-implementation of HTDemucs v4 on the Burn framework. It has a `demucs-core` library and a CLI, and is packaged in nixpkgs. | Apache-2.0 | htdemucs (4), **htdemucs_6s (6: + guitar, piano)**, htdemucs_ft (best 4). 84–333 MB. | GPU via wgpu (Vulkan on Linux); its CPU path is unclear. | Pure Rust, no C++ runtime, 6 stems. Risks: young project (~160★), and slow or absent without a GPU. |
| **[HTDemucs ONNX exports](https://huggingface.co/adowu/htdemucs-6s-onnx)** + our own `ort` wrapper | Ready-made ONNX graphs for htdemucs, htdemucs_6s and htdemucs_ft ([demucs-onnx](https://pypi.org/project/demucs-onnx/)). We would write the chunking and overlap-add (about 300 lines). | MIT (repo) | 4 or **6 stems**. 6s: 258 MB fp32 / 136 MB fp16, ~1.1 GB RAM. | CPU everywhere; GPU through ort execution providers | **Recommended built-in default.** Full control, 6 stems, works on any machine. |
| **[demucs.cpp](https://github.com/sevagh/demucs.cpp)** | A C++17 port of Demucs v3 and v4 that needs only Eigen. | MIT | htdemucs, 6s, ft | CPU | A fallback if ONNX Runtime causes packaging trouble. It would need C++ FFI. |
| **[python-audio-separator](https://pypi.org/project/audio-separator/)** | A Python CLI and library running the UVR model zoo (MDX-Net, **BS-/Mel-RoFormer**, Demucs). | MIT | Hundreds of models. RoFormer models give the best vocal and instrument quality available today. | CPU / CUDA | **An optional external backend**, which we pipe to as a subprocess. The user installs it themselves; we never bundle Python. |
| **[demucs](https://github.com/facebookresearch/demucs)** (original) | The reference Python implementation. | MIT | all Demucs models | CPU / CUDA | The original repo has been read-only since 2025. Still usable as an external CLI backend. |

Speed: HTDemucs-6s over ONNX Runtime on a modern CPU separates at about **0.2× real time**, measured on an M4 Pro: a 4-minute song takes roughly 50 s. GPU execution is at least 5× faster. Separation is therefore a one-time **background job per song with progress**, and the result is cached. It never runs in real time.

## Recommended design

1. **The `StemSeparator` trait** lives in `crates/analysis` (or a new `crates/stems`):
   - `separate(&Pcm, StemSet, progress, cancel) -> Stems`
   - Backends:
     - `onnx` (built in, the default): `ort` loading the HTDemucs ONNX graphs. **htdemucs_ft by default** (4 stems at the best quality). htdemucs is the faster option.
     - `external:audio-separator` and `external:demucs`: run the user's installed CLI on a temp WAV, read the stem files back, and stream its progress output.
     - Later, possibly `burn` (demucs-rs) for GPU without CUDA.
2. **Models are downloaded on demand**, never bundled. Each is checked against a SHA-256 manifest, stored in `$XDG_DATA_HOME/slowdown/models/` and listed in `docs/legal/MODELS.md`.
3. **The stem cache** is FLAC per stem in `$XDG_CACHE_HOME/slowdown/stems/<fast_id>/<model>/`, so reopening a song is instant. Optionally import and export **NI `.stem.mp4`** files, which Mixxx and Traktor already use.
4. **The engine stem mixer** sits right after decode, as already planned (`PLAN.md` §2, the DSP order). Each stem has its own gain, mute and solo, the stems are summed, and the sum goes to the rest of the chain. There is still **only one stretcher**, so playback CPU doesn't grow. Gain changes are ramped. While stems are in use, they are held in RAM as 16-bit (6 stems of a 4-minute song ≈ 250 MB).
5. **Mix presets are saved in the session**: per-song stem gains, plus quick presets such as "no guitar" (play along), "guitar only" (transcribe), "no drums" and "drums + bass".
6. **GUI and CLI:**
   - GUI: a "Split stems" button with progress and a stem mixer strip (faders, M/S buttons).
   - CLI: `slowdown stems split song.mp3 [--model htdemucs_6s] [--backend onnx|audio-separator]`, plus `render --stems "guitar=0,vocals=-6dB"`.

## Licensing notes (for human review)

- All the code options are MIT or Apache-2.0, which is compatible with GPL-3.0-or-later.
- The **model weights** are labelled MIT upstream, but that label is [disputed](https://huggingface.co/adefossez/HTDemucs/discussions/1): they were trained on MUSDB18 (research-only audio). This is fine for a free open-source tool that downloads models on demand. Don't bundle them, and say where they come from.
- UVR and RoFormer weights reached through audio-separator have mixed or unclear licences. Because the user installs that tool and its models themselves, those weights never pass through our distribution.
- `ort` downloads ONNX Runtime binaries at build time by default. For Nix and Flatpak builds, use its `load-dynamic` feature with the system `onnxruntime` instead (nixpkgs has it).

## Decisions (owner, 2026-11-09)

- **Four stems are enough, as long as bass and drums are separate**: vocals, drums, bass, other. The default model is **htdemucs_ft**. The 6-stem model is not needed for now.
- **Update (owner, 2026-12-07):** the default is **htdemucs**; htdemucs_ft is opt-in. The M5-03 spike measured ft at ~3× real time and 5.7 GB RAM on a 4-core CPU (ADR 0008).
- **Timing:** milestone M5 in `PLAN.md`, before 1.0 (moved from M7 by the owner on 2026-11-16).
