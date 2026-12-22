#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Smoke test of the lento-gui-qt tarball on a bare Debian 12 (ADR 0012 amendment Q17). Runs as
# root INSIDE a debian:12 container (release workflow: docker; locally: scripts/qt-dist.sh):
#   smoke.sh <dist-dir> <repo-checkout> <out-dir>
# Installs only packaging/qt/debian-12-packages.txt plus the test display and Mesa's software
# drivers (Xvfb, headless Weston, llvmpipe, lavapipe; a real desktop has its GPU driver instead),
# then: ldd over every bundled ELF; `--smoke` offscreen, under Xvfb (xcb) and under a headless
# Weston (Wayland, plus a `--shot`); `--shot` of the
#   window with the OpenGL RHI; the waveform test root (tests/gui-qt/qml/wave/WaveRoot.qml) shot
#   with OpenGL, Vulkan and the software scenegraph. The host then runs shot-check.py on
#   <out-dir>/wave-*.png (the GPU shots must show the waveform the software one lacks).
set -euo pipefail
dist=${1:?usage: smoke.sh <dist-dir> <repo> <out-dir>}; repo=${2:?}; out=${3:?}
export DEBIAN_FRONTEND=noninteractive
mkdir -p "$out"
apt-get update -q >/dev/null
# shellcheck disable=SC2046
apt-get install -y -q --no-install-recommends $(grep -v '^#' "$repo/packaging/qt/debian-12-packages.txt") \
  xvfb xauth weston libgl1-mesa-dri mesa-vulkan-drivers libvulkan1 sox >/dev/null
mkdir -p /t && cd /t
cp "$dist"/lento-gui-qt-*-linux-*.tar.gz "$dist/SHA256SUMS" .
grep -E "lento-gui-qt-.*-linux-[a-z0-9_]+\.tar\.gz$" SHA256SUMS | sha256sum -c -
tar -xzf lento-gui-qt-*-linux-*.tar.gz
cd lento-gui-qt-*-linux-*/
du -sh . | sed 's/^/bundle size: /'

missing=$(find bin lib plugins qml -type f \( -name '*.so*' -o -path bin/lento-gui-qt \) \
  -exec ldd {} \; 2>/dev/null | grep "not found" | sort -u || true)
if [ -n "$missing" ]; then echo "UNRESOLVED:"; echo "$missing"; exit 1; fi
echo "ldd: every bundled ELF resolves"

sox -n -r 44100 -c 2 -b 16 /t/tone.wav synth 12 sine 220-880 vol 0.7
export LENTO_QT_NO_AUDIO=1 QML_DISABLE_DISTANCEFIELD=1 QSG_INFO=1 QT_FORCE_STDERR_LOGGING=1 \
  XDG_RUNTIME_DIR=/tmp/xdg LENTO_CONFIG=/t/config.toml LENTO_SESSION_DIR=/t/sessions \
  LENTO_PLAYLIST_DIR=/t/playlists
mkdir -m700 -p "$XDG_RUNTIME_DIR"
X=(xvfb-run -a -s "-screen 0 1920x1080x24 -dpi 96")
fails=0
# run <name> <expect-in-log|-> <cmd...>: exit 0, no Qt load errors, and (optionally) a log line.
run() {
  local name=$1 expect=$2; shift 2
  local log="$out/$name.log" rc=0
  timeout 120 "$@" >"$log" 2>&1 || rc=$?
  local bad
  bad=$(grep -iE "is not installed|cannot load library|could not load the qt platform|failed to (load|create)|module .* not found" "$log" | head -3 || true)
  if [ "$rc" -ne 0 ] || [ -n "$bad" ] || { [ "$expect" != - ] && ! grep -qiE "$expect" "$log"; }; then
    echo "RUN $name: FAIL (exit $rc)"; [ -n "$bad" ] && echo "$bad"; tail -6 "$log"; fails=$((fails + 1))
  else
    local seen=""
    [ "$expect" = - ] || seen=$(grep -ioE "($expect).{0,40}" "$log" | head -1)
    echo "RUN $name: PASS $seen"
  fi
}
wave=(--qml "file://$repo/apps/gui-qt/tests/gui-qt/qml/wave/WaveRoot.qml" --song /t/tone.wav)
run smoke-offscreen - env QT_QPA_PLATFORM=offscreen ./lento-gui-qt --smoke
run smoke-xcb - "${X[@]}" env QT_QPA_PLATFORM=xcb ./lento-gui-qt --smoke
# Wayland: a headless Weston (pixman); the client renders with llvmpipe into wl_shm buffers.
weston --backend=headless-backend.so --socket=wl-smoke --idle-time=0 >"$out/weston.log" 2>&1 &
weston_pid=$!
for _ in $(seq 50); do [ -S "$XDG_RUNTIME_DIR/wl-smoke" ] && break; sleep 0.2; done
W=(env QT_QPA_PLATFORM=wayland WAYLAND_DISPLAY=wl-smoke)
run smoke-wayland - "${W[@]}" ./lento-gui-qt --smoke
run shot-wayland - "${W[@]}" ./lento-gui-qt --shot "$out/window-wayland.png"
kill "$weston_pid" 2>/dev/null || true; wait "$weston_pid" 2>/dev/null || true
run shot-window-gl "backend.*opengl|opengl.*backend" "${X[@]}" env QT_QPA_PLATFORM=xcb \
  QSG_RHI_BACKEND=opengl ./lento-gui-qt --shot "$out/window-gl.png"
run wave-gl "backend.*opengl|opengl.*backend" "${X[@]}" env QT_QPA_PLATFORM=xcb \
  QSG_RHI_BACKEND=opengl ./lento-gui-qt "${wave[@]}" --shot "$out/wave-gl.png"
run wave-vulkan "backend.*vulkan|vulkan.*backend" "${X[@]}" env QT_QPA_PLATFORM=xcb \
  QSG_RHI_BACKEND=vulkan ./lento-gui-qt "${wave[@]}" --shot "$out/wave-vulkan.png"
run wave-software - "${X[@]}" env QT_QPA_PLATFORM=xcb QT_QUICK_BACKEND=software \
  ./lento-gui-qt "${wave[@]}" --shot "$out/wave-software.png"
grep -hiE "GL_RENDERER|renderer|device name" "$out"/wave-gl.log "$out"/wave-vulkan.log | sort -u | head -4 || true
chmod -R a+rw "$out"
exit "$fails"
