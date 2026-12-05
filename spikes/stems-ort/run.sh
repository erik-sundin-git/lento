#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Reproduce the M5-03 spike: fetch models (SHA-256 checked, outside the repo), build, run both.
# Usage (from spikes/stems-ort, inside `nix develop` of the repo root): ./run.sh [threads] [seconds]
set -euo pipefail
THREADS=${1:-4}; SECS=${2:-30}
M=${STEMS_MODELS:-$HOME/stems-models}; OUT=${STEMS_OUT:-/tmp/stems-out}
mkdir -p "$M"
get() { # file sha256
  [ -f "$M/$1" ] || curl -sSL -o "$M/$1" "https://huggingface.co/smank/htdemucs-onnx/resolve/main/$1"
  echo "$2  $M/$1" | sha256sum -c --quiet
}
get htdemucs.onnx    d2b401f322558cd57d67a752ed7be3fa55178a0626011eda8ac7bb74e17280c0
get htdemucs_ft.onnx f44c3550b1c78a7fab905cad1cccedcf1f149a4cd2ce17e3eb0b7841e31ffca3
ORT=$(nix build nixpkgs#onnxruntime --no-link --print-out-paths | head -1)
export ORT_DYLIB_PATH=$ORT/lib/libonnxruntime.so
echo "onnxruntime: $ORT"; nproc; grep -m1 'model name' /proc/cpuinfo
cargo build --release -q
for m in ${STEMS_MODELS_RUN:-htdemucs htdemucs_ft}; do
  echo "=== $m threads=$THREADS"
  "${CARGO_TARGET_DIR:-target}/release/stems-ort-spike" "$M/$m.onnx" "$OUT/$m" "$THREADS" "$SECS" 2>&1 \
    | grep -E '^(load|stem|residual|segments|peak)'
done
