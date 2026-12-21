#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# S3: the 8 s zoom run on Wayland (threaded and basic render loop) and X11 (XWayland), at
# dpr 1 and 1.5, RUNS runs each (default 2). Needs an unlocked screen with the window visible
# and an idle machine. Usage (inside `nix develop`, after `cargo build --release`): ./s3-matrix.sh
set -u
runs=${RUNS:-2}
for dpr in 1 1.5; do
  for env in QSG_RENDER_LOOP=threaded QSG_RENDER_LOOP=basic QT_QPA_PLATFORM=xcb; do
    for r in $(seq "$runs"); do
      echo "== dpr=$dpr $env run$r load=$(cut -d' ' -f1 /proc/loadavg)"
      timeout 60 env QT_SCALE_FACTOR="$dpr" "$env" ./target/release/qt-spike zoom 2>&1 |
        grep -E '^(frames|frame interval|GUI)'
    done
  done
done
