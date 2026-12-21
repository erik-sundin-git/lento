#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# S5: render the spike window headless with software Vulkan (lavapipe) under Xvfb, twice,
# and compare. Usage (inside `nix develop`): ./shot.sh OUTDIR
set -euo pipefail
out=${1:?outdir}
mkdir -p "$out"
# Nothing from the desktop session may leak in: the host's QT_QPA_PLATFORMTHEME (qt5ct/qt6ct)
# changed the font and palette, which moved the whole layout by a few px (host vs vps 1.87 %).
desk=(-u WAYLAND_DISPLAY -u DISPLAY -u QT_QPA_PLATFORMTHEME -u QT_STYLE_OVERRIDE -u QT_SCALE_FACTOR
  -u QT_SCREEN_SCALE_FACTORS -u QT_FONT_DPI -u QT_ENABLE_HIGHDPI_SCALING -u QT_AUTO_SCREEN_SCALE_FACTOR
  -u XDG_CURRENT_DESKTOP -u DESKTOP_SESSION -u KDE_FULL_SESSION -u GTK_THEME -u XDG_CONFIG_DIRS)
for i in 1 2; do
  env "${desk[@]}" XDG_CONFIG_HOME="$(mktemp -d)" xvfb-run -a -s "-screen 0 1920x1080x24 -dpi 96" \
    env QT_QPA_PLATFORM=xcb QSG_RHI_BACKEND=vulkan VK_DRIVER_FILES="$LAVAPIPE_ICD" \
    QT_QPA_PLATFORMTHEME= QT_QUICK_CONTROLS_STYLE=Fusion \
    ./target/release/qt-spike shot "$out/shot$i.png" >/dev/null 2>&1
done
python3 "$(dirname "$0")/pixdiff.py" "$out/shot1.png" "$out/shot2.png"
sha256sum "$out"/shot*.png
