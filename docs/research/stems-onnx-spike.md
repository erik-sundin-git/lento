<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Spike M5-03: HTDemucs ONNX through `ort` (2026-12-05)

Code: `spikes/stems-ort/` (outside the workspace; `run.sh` fetches the models, builds and runs both). Decision draft: `docs/adr/0008-stems-onnx.md`. Background: `docs/research/stems.md`.

**Result: it works.** `ort` 2.0.0-rc.15 (`load-dynamic`, feature `api-24`) loads a system `libonnxruntime.so` and runs both models. Speed is far slower than the 0.2x real time quoted in `stems.md` (see Measurements).

## Sources of the graphs (not committed, downloaded on demand)

| Graph | Source | Licence label | Size | SHA-256 |
|---|---|---|---|---|
| htdemucs | huggingface.co/smank/htdemucs-onnx `htdemucs.onnx` | MIT | 304 MB | `d2b401f322558cd57d67a752ed7be3fa55178a0626011eda8ac7bb74e17280c0` |
| htdemucs_ft (4-model bag fused into one graph) | same repo, `htdemucs_ft.onnx` | MIT | 811 MB | `f44c3550b1c78a7fab905cad1cccedcf1f149a4cd2ce17e3eb0b7841e31ffca3` |

- Contract: input `mix` `[1,2,N]` f32, output `sources` `[1,4,2,N]` in the order drums, bass, other, vocals. **STFT/iSTFT are inside the graph** (conv-based, from the Mixxx demucs fork, MIT), so Rust only does chunking and overlap-add. `N` is dynamic; htdemucs is trained on 7.8 s (343 980 samples) and the spike uses that.
- The ft graph runs all four fine-tuned sub-models and takes each one's specialty stem, so it costs 4x htdemucs.
- Alternative, per-sub-model graphs: `StemSplitio/htdemucs-ft-{drums,bass,other,vocals}-onnx` (MIT, 316 MB each, SHA-256 of vocals `8c5d5e2d...fd544d`). Fixed input shape, output `stems`, only the specialty row is valid. Tried vocals only: 4.1x real time and **8.1 GB peak RSS** on the loaded host, worse than the smank graphs.
- Others seen: `kjcpc/htdemucs-onnx` (`.ort` format, no licence label), `Kani95/htdemucs-ft-ort` (174 MB, Apache-2.0 label, not tried), `adowu/htdemucs-6s-onnx` (6 stems, not needed).
- No export recipe was needed. If the owner wants a reproducible build: the Mixxx fork (`github.com/mixxxdj/demucs`) has the ONNX-exportable HTDemucs; run its export once, outside the app, and host or pin the result.

## Weights licence

- Upstream code and weights: MIT, Meta Platforms (facebookresearch/demucs LICENSE). Trained on MUSDB18-HQ plus 800 extra songs that are not public; MUSDB18 is research-only audio, so the MIT label on the weights is disputed (see `stems.md`). The ONNX files are third-party conversions of those weights; the converters label them MIT.
- Consequence (unchanged from `stems.md`): download on demand, never bundle, list in `docs/legal/MODELS.md`, owner review.
- `ort` is MIT OR Apache-2.0; onnxruntime is MIT (nixpkgs 1.24.4 on the host, 1.27.1 on the vps).

## Measurements

30 s generated clip (bass, chords, vibrato lead, kick, hats; 44.1 kHz stereo), 5 segments of 7.8 s, overlap 25 %, triangular weights as in demucs `apply_model`, whole-track mean/std normalisation. 4 intra-op threads.

| Machine | Model | Session options | s of compute per audio minute | Peak RSS |
|---|---|---|---|---|
| vps, AMD EPYC 4 cores, ort 1.27.1, idle | htdemucs | default | 65 | 1.73 GB |
| same | htdemucs | `STEMS_LOWMEM` (no memory pattern, opt level 1) | **45** | **1.09 GB** |
| same | htdemucs_ft | default | 277 | 7.2 GB |
| same | htdemucs_ft | `STEMS_LOWMEM` | **183** | **5.7 GB** |
| host i7-8650U, ort 1.24.4, load average 21 to 25 (other agents building) | htdemucs | default | 175 (8 threads: 180) | 1.7 GB |
| same | htdemucs | `STEMS_LOWMEM` | 190 | 1.07 GB |

- Host numbers are **not usable**: load average was 21 to 25 on 8 threads during every run, so the clip took about 3x its idle time. They show only the memory figures. Re-measure on an idle host.
- Real time factor on the vps: 0.76 (htdemucs) and 3.0 (ft). A 4-minute song: about 3 min (htdemucs) or 12 min (ft). That is 4 to 10x slower than the 0.2 to 0.4x in PLAN.md (which came from an M4 Pro).
- Stems sum to the input with a residual of **-27.9 dB** (htdemucs) and **-17.5 dB** (ft) relative to input power. The ft number is lower because each sub-model only contributes its own stem, so the sum is not constrained to equal the mix. Both are on a synthetic clip, where the "vocals" stem is near silent (-57 dBFS) and the numbers say nothing about quality. A real CC0 song is needed for quality and residual figures.
- Model load: 3 to 4 s (htdemucs), 19 s (ft, vps). Not included in the figures above.

## Problems

- `ort` rc.12 (api-23 bindings) fails to compile with `load-dynamic` and default API level against a newer runtime; rc.15 with `api-24` builds and loads onnxruntime 1.24 and 1.27. Pin `ort` exactly (release candidates break between versions) and match the `api-NN` feature to the lowest runtime we support.
- `ort::init_from(path)` needs the library path at run time (`ORT_DYLIB_PATH` or a search); in Nix/Flatpak set it in the wrapper.
- ft peak RSS of 5.7 to 7.2 GB breaks 8 GB machines. Run the four sub-models one at a time (separate sessions, drop each after use) to bring it near the htdemucs figure; not tested here.
- Compute is far above the target; mitigations to test: fp16 weights (smank/StemSplitio ship them, not tried), 2 segments in flight, shorter overlap (10 %), `htdemucs` as the default with ft as an option, GPU execution providers.
- `scripts/vps run` does not rsync `spikes/`; the spike was copied by hand to `~/stems-spike` on the vps.
