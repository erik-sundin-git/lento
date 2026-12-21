#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# S5: render the spike window headless with software Vulkan (lavapipe) under Xvfb, twice,
# and compare. Usage (inside `nix develop`): ./shot.sh OUTDIR
set -euo pipefail
out=${1:?outdir}
mkdir -p "$out"
for i in 1 2; do
  env -u WAYLAND_DISPLAY xvfb-run -a -s "-screen 0 1920x1080x24" \
    env QT_QPA_PLATFORM=xcb QSG_RHI_BACKEND=vulkan VK_DRIVER_FILES="$LAVAPIPE_ICD" \
    QT_QUICK_CONTROLS_STYLE=Fusion ./target/release/qt-spike shot "$out/shot$i.png" >/dev/null 2>&1
done
python3 "$(dirname "$0")/pixdiff.py" "$out/shot1.png" "$out/shot2.png"
sha256sum "$out"/shot*.png
