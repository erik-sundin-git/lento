<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Downloaded models

Lento's stem splitter (SPEC-DSP-041, ADR 0008) needs a neural network model. Models are **downloaded on demand and never bundled** with the source, the binaries or any package. The user starts the download; the file is checked against the SHA-256 below and rejected if it differs. Licence position approved by the owner on 2026-12-05.

| Model id | Source | Licence label | Size (bytes) | SHA-256 |
|---|---|---|---|---|
| `htdemucs` (default) | https://huggingface.co/smank/htdemucs-onnx/resolve/main/htdemucs.onnx | MIT | 304,321,552 | `d2b401f322558cd57d67a752ed7be3fa55178a0626011eda8ac7bb74e17280c0` |
| `htdemucs_ft` (best quality, slow) | https://huggingface.co/smank/htdemucs-onnx/resolve/main/htdemucs_ft.onnx | MIT | 810,972,210 | `f44c3550b1c78a7fab905cad1cccedcf1f149a4cd2ce17e3eb0b7841e31ffca3` |

Both yield the stems `drums`, `bass`, `other`, `vocals` (in that order, read from the manifest in `crates/stems/src/models.rs`).

## Provenance and licence

- The weights are Meta Platforms' HTDemucs (facebookresearch/demucs), MIT licensed. The files above are third-party ONNX conversions by the repository owner `smank`, who labels them MIT.
- Training data: MUSDB18-HQ plus 800 additional private songs. MUSDB18 audio is research-only, so the MIT label on the trained weights is disputed (`docs/research/stems.md`). This is the reason the models are fetched by the user's own action and not redistributed by this project.
- Hashes come from the spike `docs/research/stems-onnx-spike.md`; sizes and hashes were re-checked against the repository's published size and ETag headers on 2026-12-07.

## Where files go

`$XDG_DATA_HOME/lento/models/` (else `~/.local/share/lento/models/`). A small `<model>.onnx.sha256ok` sidecar remembers a verified hash by size and modification time.
