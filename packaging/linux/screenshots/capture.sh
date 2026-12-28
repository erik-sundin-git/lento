#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# From the repository root in nix develop, after cargo build -p lento-gui.
set -eu
dir="$PWD/packaging/linux/screenshots"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
export LENTO_SESSION_DIR="$tmp/sessions" LENTO_PLAYLIST_DIR="$tmp/playlists"
export LENTO_CONFIG="$tmp/config.toml" XDG_CACHE_HOME="$tmp/cache" LENTO_QT_NO_AUDIO=1
mkdir -p "$LENTO_PLAYLIST_DIR"
printf '[gui]\ntheme = "dark"\nlanguage = "en"\n' > "$LENTO_CONFIG"

# A synthetic track with alternating dynamics and a 120 BPM pulse.
song="$tmp/Aurora.wav"
ffmpeg -loglevel error -f lavfi -i \
    'aevalsrc=(0.55*sin(2*PI*220*t)+0.28*sin(2*PI*330*t)+0.15*sin(2*PI*440*t))*(0.25+0.45*exp(-4*mod(t\,0.5))+0.30*exp(-7*mod(t\,2)))*(0.63+0.12*sin(1.7*t)+0.11*sin(0.25*t)+0.14*between(t\,24\,40))*min(1\,t/5)*min(1\,(88-t)/8):s=16000:d=88' "$song"
printf '%s\n' "$song" > "$LENTO_PLAYLIST_DIR/Practice.m3u8"

unset WAYLAND_DISPLAY QT_SCALE_FACTOR QT_SCREEN_SCALE_FACTORS QT_STYLE_OVERRIDE
export QT_FORCE_STDERR_LOGGING=1 QT_QPA_PLATFORM=xcb QT_QPA_PLATFORMTHEME='' QT_QUICK_CONTROLS_STYLE=Fusion
export QSG_RHI_BACKEND=vulkan VK_DRIVER_FILES="$LAVAPIPE_ICD"
xvfb-run -a -s "-screen 0 1920x1080x24 -dpi 96" target/debug/lento-gui \
    --qml "file://$dir/MainShot.qml" --song "$song" --shot "$dir/main.png"
