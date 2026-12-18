<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Lead vs. backing vocals separation: candidates and recommendation (M7-01)

Researched 2026-12-18 from public pages only (model cards, repos, PyPI, benchmark tables). No models were downloaded, nothing was run. Several pages could not be read in full (one Hugging Face repo returned 401; the UVR model repo shows no licence text), so every "unknown" below means "not found on a public page", not "proprietary". Licences must be re-checked on the primary page before M7-02 is finalised.

## Summary

- Best open quality today is the **RoFormer karaoke family** (Mel-Band and BS) trained by community authors and run through `audio-separator`. None of them states a weight licence we could find. Treat all of them as "unclear, user-installed only".
- All of them run as an **external backend** on the user's machine, which matches owner decision D1 (external first). Nothing in this note allows shipping any of them built-in today.
- A second pass on the cached `vocals` stem (D2) is supported by published numbers ("extract vocals first"), at a cost of roughly 0.2 to 1 dB lead SDR vs. running on the full mix. Our stem is `htdemucs` vocals, not the RoFormer vocal pass those benchmarks used, so expect a small further loss and measure it.
- A clean built-in model does not exist yet. Path to one: ask the authors for a licence, or a permissively licensed checkpoint; training our own on open data is out of scope for M7.

## 1. Candidates

SDR figures are from the MVSEP karaoke benchmark page ([mvsep.com/algorithms/76](https://mvsep.com/algorithms/76)), the vendor's own evaluation on its own test set: comparable between rows, not independent and not comparable with MUSDB numbers. "Vocals first" means the benchmark ran a vocal-extraction pass before the karaoke model. n.a. = not reported.

| Model (audio-separator filename) | Arch | Authors | Lead / back SDR, full mix | Lead / back SDR, vocals first | Code licence | Weight licence |
|---|---|---|---|---|---|---|
| `mel_band_roformer_karaoke_aufr33_viperx_sdr_10.1956.ckpt` | Mel-Band RoFormer | aufr33, viperx | 9.45 / n.a. | 9.22 / 5.27 | arch code MIT (`lucidrains/BS-RoFormer`) | **unknown**: HF mirror [jarredou/aufr33-viperx-karaoke-melroformer-model](https://huggingface.co/jarredou/aufr33-viperx-karaoke-melroformer-model) returned 401 |
| `mel_band_roformer_karaoke_becruily.ckpt` | Mel-Band RoFormer | becruily | 9.61 / n.a. | 8.98 / 4.98 | as above | **unknown**: [card](https://huggingface.co/becruily/mel-band-roformer-karaoke) has an empty README, no licence field |
| `mel_band_roformer_karaoke_gabox.ckpt`, `..._gabox_v2.ckpt` | Mel-Band RoFormer | gabox | 9.67 / n.a. | 9.36 / 5.46 | as above | **unknown** |
| `bs_roformer_karaoke_frazer_becruily.ckpt` | BS-RoFormer | frazer, becruily | 10.10 / n.a. | n.a. | as above | **unknown** |
| `bs_roformer_karaoke_anvuew.ckpt` | BS-RoFormer | anvuew | 10.22 / n.a. | n.a. | as above | **unknown** (a third-party collection claims MIT for "all upstream releases", [AEmotionStudio/roformer-models](https://huggingface.co/AEmotionStudio/roformer-models/blob/main/README.md); secondhand, unverified) |
| MVSEP "BS Roformer 124 bands" | BS-RoFormer | MVSEP team | 10.77 / 7.03 | n.a. | n.a. | hosted service only, no download, not usable offline |
| `UVR_MDXNET_KARA_2.onnx` ("MDX-B Karaoke") | MDX-Net (ONNX) | UVR / Anjok07, aufr33 | 7.42 / n.a. | 8.28 / 4.46 | UVR code MIT ([Anjok07/ultimatevocalremovergui](https://github.com/Anjok07/ultimatevocalremovergui)) | **unclear**: one card says MIT, another CC-BY-NC-4.0 for sibling UVR weights; [TRvlvr/model_repo releases](https://github.com/TRvlvr/model_repo/releases) show no per-file licence |
| `UVR-BVE-4B_SN-44100-1.pth` (background vocal extraction) | VR-arch (CNN) | UVR | n.a. / 0.87 | n.a. | MIT (UVR) | unclear (as above); poor quality, reject |
| `karokee_4band_v2_sn`, `HP-KAROKEE-MSB2-3BAND-3090` | VR-arch | UVR | 6.72, 6.42 / n.a. | n.a. | MIT | unclear; superseded |

Common facts:

- **Sample rate**: 44.1 kHz stereo for the families above (not individually verified: read `audio.sample_rate` in each model's YAML when a profile is written; audio-separator resamples input itself).
- **Size**: not shown on the pages we could read. From general experience RoFormer checkpoints are several hundred MB and MDX-Net ONNX about 50 to 70 MB: unverified. Record exact sizes and sha256 when a file is approved (section 4).
- **Input**: trained for a **full mix**, returning a lead vocal stem and a "karaoke" stem (everything else: backing vocals plus instrumental). On a vocals-only input they still work (the "vocals first" columns), and then the non-lead stem is our `backing`. Which stem is which must be set per model by name, never by output order. Behaviour on htdemucs vocals needs measuring (section 5).
- **Architecture code**: `lucidrains/BS-RoFormer` (BS- and Mel-Band RoFormer) is MIT ([PyPI bs-roformer](https://pypi.org/project/bs-roformer/)). Papers: [BS-RoFormer arXiv 2309.02612](https://arxiv.org/abs/2309.02612), [Mel-RoFormer arXiv 2409.04702](https://arxiv.org/abs/2409.04702). Code is not the issue; weights are.
- **Runtime class**: RoFormers are heavy attention models; expect slower than real time on a 4-core CPU (a GPU is recommended in practice). MDX-Net ONNX is much lighter (CPU feasible) but 2 to 3 dB lower lead SDR. All of this is estimate; measure (section 5).
- **ONNX**: MDX-Net models are already `.onnx`. RoFormer checkpoints are PyTorch `.ckpt`; no official ONNX found. Export is feasible in principle (move STFT/iSTFT out of the graph as our htdemucs path does; rotary embeddings and `einops` ops are the usual export snags). A community Core ML conversion of a vocal (not karaoke) Mel-Band model exists ([mlboydaisuke/MelBandRoformer-Vocal-CoreAI](https://huggingface.co/mlboydaisuke/MelBandRoformer-Vocal-CoreAI)), not vetted.
- **Demucs family**: no lead/backing Demucs model found; `htdemucs` gives drums/bass/other/vocals only. No other open lead/backing model with a stated licence was found.

## 2. How `audio-separator` runs these models

Sources: [github.com/nomadkaraoke/python-audio-separator](https://github.com/nomadkaraoke/python-audio-separator) (MIT; asks users of UVR models to credit UVR), [PyPI audio-separator](https://pypi.org/project/audio-separator/), model list `audio_separator/models.json` in the repo.

- Install: `pip install "audio-separator[cpu]"` (or `[gpu]`); command `audio-separator`.
- Select: `-m/--model_filename <file>`, e.g. `-m mel_band_roformer_karaoke_aufr33_viperx_sdr_10.1956.ckpt`. First use downloads the checkpoint and its YAML into `--model_file_dir` (default `/tmp/audio-separator-models/`, env `AUDIO_SEPARATOR_MODEL_DIR`). A Lento profile should point this at its own models directory and only run when the user chose to install the model.
- `-l/--list_models` (with `--list_filter`, `--list_limit`, `--list_format`) prints the zoo; needs network on first call.
- Output: `--output_dir <dir>`, `--output_format` (CLI default FLAC; pass WAV or FLAC explicitly), `--single_stem <name>` writes one stem, `--custom_output_names '<json>'` renames stems. Default file name `<input>_(<Stem>)_<model>.<ext>`.
- Stem names come from the model's YAML (`training.instruments`); the README does not list them for the karaoke models. **Not verified**: M7-04 must read each supported model's YAML once and hard-code the name to `lead`/`backing` mapping in the profile.
- Input: any common audio file path. The README says nothing about vocals-only input, and nothing in the CLI rejects it. Write the cached `vocals` stem to a temp WAV and pass it as a normal file.
- Progress: tqdm-style output on stderr; parse it like the existing external stems backend, or fall back to a spinner.
- Tuning flags for RoFormer/MDXC (names vary by version, pin a minimum version and check `--help`): `--mdxc_segment_size`, `--mdxc_overlap`, `--mdxc_batch_size`, `--use_autocast`.
- A `karaoke` ensemble preset exists (3 models, `avg_wave`, "lead vocal removal"): slower, not needed.

Illustrative call: `audio-separator <vocals.wav> -m mel_band_roformer_karaoke_aufr33_viperx_sdr_10.1956.ckpt --model_file_dir <lento models dir> --output_dir <tmp> --output_format WAV`

## 3. What could ever be built in

Built-in means as for htdemucs (ADR 0008): the app downloads weights from a URL listed in `docs/legal/MODELS.md`, under a licence that allows redistribution and does not conflict with GPL-3.0-or-later.

- **No current candidate qualifies.** No karaoke checkpoint has a stated weight licence, and training data is undocumented. htdemucs is already a "disputed label" case; these are weaker (no licence text at all).
- A candidate becomes eligible when its repo or card names a licence (MIT, Apache-2.0, CC0, CC-BY or other GPL-compatible), the author confirms the data situation, and the file has a stable URL and sha256. Cheap action: ask the authors (becruily, aufr33, viperx, gabox, anvuew) on Hugging Face or GitHub for a licence statement.
- **Engineering needed** if one qualifies (later issue): ONNX export of the model body with STFT/mel-band split and iSTFT done in Rust like `crates/stems` (or in-graph if the ONNX op set allows), fixed-size chunking with windowed overlap-add (chunk length from the model YAML, overlap 25 to 50 %), a parity test against PyTorch output within tolerances, a model entry with sha256, and a CPU time budget set in the ADR. `ort` is already approved (ADR 0008), so no new dependency.
- `UVR_MDXNET_KARA_2.onnx` needs no export, only STFT chunking, and is the cheapest built-in candidate if its licence is clarified, at lower quality.

## 4. Recommendation for ADR 0011 and proposed MODELS.md rows

1. Adopt D1 (c) and D2: external `audio-separator` backend first, second pass on the cached `vocals` stem, nested stems `vocals/lead` and `vocals/backing`, cache key = parent stem hash + model id + profile version.
2. One **default profile** plus user-chosen model by filename. Proposed default: `mel_band_roformer_karaoke_aufr33_viperx_sdr_10.1956.ckpt` (the most widely used karaoke checkpoint in audio-separator's list, with a numeric SDR in its name); gabox and becruily are close alternatives. Confirm with the section 5 measurement on our own htdemucs vocals before fixing it.
3. Mark the profile "user installs the tool and the model; the model licence is the user's responsibility", as for the other audio-separator profiles (`docs/research/stems.md`, licensing notes). Show model name and a licence note when selected. Lento never downloads these weights.
4. Per-model stem-mapping table, checked against the YAML at first use; unknown models need an explicit mapping in config.
5. Track a built-in path as a follow-up (author licence requests; MDX-Net ONNX as the cheap candidate).
6. Document the quality caveat: backing SDR is about 5 dB, well below lead; dense harmonies are imperfect.

Proposed `docs/legal/MODELS.md` rows (NOT applied; owner-reserved). They are external models, never downloaded by Lento, so they belong in a separate table "External models (user installs; not downloaded or redistributed by Lento)". Size and sha256 are to be filled from the exact files by whoever approves them.

| Model id | Source | Licence label | Size (bytes) | SHA-256 |
|---|---|---|---|---|
| `mel_band_roformer_karaoke_aufr33_viperx_sdr_10.1956.ckpt` | via `audio-separator` model list (mirror https://huggingface.co/jarredou/aufr33-viperx-karaoke-melroformer-model) | unknown | TBD | TBD |
| `mel_band_roformer_karaoke_becruily.ckpt` | https://huggingface.co/becruily/mel-band-roformer-karaoke | unknown | TBD | TBD |
| `bs_roformer_karaoke_anvuew.ckpt` | via `audio-separator` model list | unknown | TBD | TBD |
| `UVR_MDXNET_KARA_2.onnx` | via `audio-separator` model list (UVR model repo https://github.com/TRvlvr/model_repo/releases) | conflicting statements (MIT vs CC-BY-NC-4.0 for sibling UVR weights) | TBD | TBD |

## 5. Measurement plan on the vps (later; no runs now)

One job at a time (`flock ~/vps.lock`, `scripts/vps`), after the owner approves adding `audio-separator` to `flake.nix` (vps tools via nix are allowed).

1. Inputs: three clips of 60 s from the fixtures manifest (CC0/CC-BY) or generated, plus their `vocals` stems from our own htdemucs backend. Without lead/backing ground truth, judge by a null test (lead + backing against the input, within tolerance), leakage by spectral correlation, and listening, not SDR.
2. For 3 or 4 candidate models run `audio-separator <vocals.wav> -m <model> ...` on CPU with 4 threads, cold (includes model load) and warm.
3. Record per run: wall time per audio-minute and user time (`/usr/bin/time -v`), peak RSS (`Maximum resident set size`), model load time, and the effect of `--mdxc_overlap` 2 vs 8 on time. One CSV line per run in the scratchpad; summarise in `docs/milestones/M7.md`; no audio committed.
4. Quality: full-mix input vs. htdemucs-vocals input (the D2 loss), and overlap 2 vs 8.
5. Decide: default model, whether CPU is acceptable (threshold to be set in ADR 0011), and whether the UI shows a GPU hint.

## Open questions for the owner

- May we contact the model authors under the project's name to ask for a licence statement (section 3)?
- Approve adding `audio-separator` to `flake.nix` for the vps measurement.
- Accept "unknown weight licence, user-installed only" for the default profile, as with the other audio-separator profiles?
