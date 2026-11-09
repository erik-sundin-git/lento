#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Run the egui_kittest tests with no display at all (no Wayland, no X11).
# Pass UPDATE_SNAPSHOTS=1 to (re)write tests/snapshots/*.png.
# Optional: SOFTWARE_ONLY=1 restricts Vulkan to lavapipe from the flake's mesa.
set -eu
cd "$(dirname "$0")"
unset WAYLAND_DISPLAY DISPLAY
if [ "${SOFTWARE_ONLY:-0}" = 1 ]; then
  export VK_DRIVER_FILES="$LAVAPIPE_ICD"
fi
cargo test --release "$@"
