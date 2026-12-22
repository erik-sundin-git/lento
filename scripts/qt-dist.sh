#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Local run of the release's Qt tarball steps (ADR 0012 amendment Q17): build `cargo xtask
# dist-qt` in ubuntu:22.04 (glibc 2.35, the release baseline) against the pinned aqtinstall Qt,
# then run packaging/qt/smoke.sh in a bare debian:12 and check the waveform shots.
#   scripts/qt-dist.sh {build|smoke|all|clean|sh <image> <cmd>}     WORK=~/qt-dist (default)
#   RUNNER=docker|podman  real containers (default: whichever exists);
#   RUNNER=bwrap          the vps (no newuidmap, so no rootless containers): Podman only pulls
#                         and exports the images; bubblewrap runs uid 0 in those rootfs trees
#                         (as spikes/qt-spike/s6-bundle.sh). Heavy: on the vps use
#                         `scripts/vps run <worktree> <tag> -- scripts/qt-dist.sh all`.
# Results: $WORK/dist (tarball, Qt source asset, SBOM, SHA256SUMS), $WORK/out (PNGs, logs).
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
W=${WORK:-$HOME/qt-dist}
mkdir -p "$W/work" "$W/out"
if [ -z "${RUNNER:-}" ]; then
  if command -v docker >/dev/null; then RUNNER=docker
  elif command -v podman >/dev/null; then RUNNER=podman
  else RUNNER=bwrap; fi
fi
RB_VERSION=4.0.0
RB_SHA256=af050313ee63bc18b35b2e064e5dce05b276aaf6d1aa2b8a82ced1fe2f8028e9
CYCLONEDX_VERSION=0.5.9

# ct <image> <script>: run bash <script> as root in <image>, $W/work at /work, network on.
ct() {
  local image=$1 script=$2
  case $RUNNER in
    docker|podman) "$RUNNER" run --rm -v "$W/work:/work" "docker.io/library/$image" bash -euo pipefail -c "$script" ;;
    bwrap)
      local rf="$W/rf-${image%%:*}"
      [ -d "$rf/bin" ] || pull "$image" "$rf"
      # --die-with-parent + own pid namespace: nothing started inside outlives the run.
      nix shell nixpkgs#bubblewrap -c bwrap --die-with-parent --clearenv --unshare-user --uid 0 --gid 0 \
        --unshare-pid --unshare-ipc --bind "$rf" / --dev /dev --proc /proc --tmpfs /tmp \
        --tmpfs /run --bind "$W/work" /work --ro-bind /etc/resolv.conf /etc/resolv.conf \
        --setenv HOME /root --setenv DEBIAN_FRONTEND noninteractive \
        --setenv PATH /root/.cargo/bin:/root/.local/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin \
        bash -euo pipefail -c "echo 'APT::Sandbox::User \"root\";' > /etc/apt/apt.conf.d/99sandbox; dpkg --configure -a >/dev/null 2>&1 || true; $script" ;;
    *) echo "RUNNER must be docker, podman or bwrap" >&2; exit 2 ;;
  esac
}
pull() {
  local pm="nix shell nixpkgs#podman nixpkgs#crun -c unshare -Urm podman --root $W/pm --runroot /tmp/qtd-run --tmpdir /tmp/qtd-run/tmp --cgroup-manager=cgroupfs --events-backend=file --runtime-flag root=/tmp/qtd-run/crun --storage-driver vfs --storage-opt vfs.ignore_chown_errors=true"
  mkdir -p /tmp/qtd-run/tmp "$2"
  $pm rm -f qtd >/dev/null 2>&1 || true
  $pm create --name qtd "docker.io/library/$1" >/dev/null
  $pm export qtd | tar -x -C "$2"; $pm rm qtd >/dev/null
}
# dpkg's chown of its log fails in the single-id bwrap namespace; `dpkg --configure -a` recovers.
APT='apt-get -qq -o Dpkg::Use-Pty=0'
apt_install() { echo "$APT update && { $APT install -y --no-install-recommends $* >/dev/null || dpkg --configure -a >/dev/null; }"; }

build() {
  rsync -a --delete --exclude /target --exclude /dist --exclude /.git "$repo/" "$W/work/src/"
  local t0=$SECONDS
  ct ubuntu:22.04 "
    $(apt_install ca-certificates curl git rsync xz-utils build-essential cmake lld pkg-config meson \
      ninja-build libclang-dev libasound2-dev libdbus-1-dev libxkbcommon-dev libwayland-dev \
      libx11-dev libgl-dev libegl-dev libfontconfig1-dev libvulkan-dev patchelf jq python3-pip)
    [ -x /root/.cargo/bin/cargo ] || curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal >/dev/null
    f=rubberband-$RB_VERSION.tar.bz2; mkdir -p /work/rb
    if [ ! -f /work/rb/prefix/lib/pkgconfig/rubberband.pc ]; then
      curl -fsSL -o /work/rb/\$f https://breakfastquay.com/files/releases/\$f
      echo '$RB_SHA256  /work/rb/'\$f | sha256sum -c --quiet -
      tar -xjf /work/rb/\$f -C /work/rb && cd /work/rb/rubberband-$RB_VERSION
      meson setup build --prefix=/work/rb/prefix --libdir=lib --buildtype=release \
        --default-library=static -Dfft=builtin -Dresampler=builtin -Dcmdline=disabled \
        -Dladspa=disabled -Dlv2=disabled -Dvamp=disabled -Djni=disabled -Dtests=disabled >/dev/null
      ninja -C build install >/dev/null
    fi
    command -v cargo-cyclonedx >/dev/null || cargo install -q --locked cargo-cyclonedx --version $CYCLONEDX_VERSION
    bash /work/src/packaging/qt/fetch.sh /work/qt | tail -2 > /work/qt.env
    while IFS='=' read -r k v; do export \"\$k=\$v\"; done < /work/qt.env
    export PKG_CONFIG_PATH=/work/rb/prefix/lib/pkgconfig LENTO_RUBBERBAND_SRC=/work/rb/\$f
    cd /work/src && rm -rf dist && cargo xtask dist-qt 2>&1 | tail -6"
  rm -rf "$W/dist"; cp -a "$W/work/src/dist" "$W/dist"
  echo "BUILD_SECONDS=$((SECONDS - t0))"
  ls -l "$W/dist" | awk 'NR > 1 {print $5, $9}'
}

smoke() {
  rm -rf "$W/work/out" "$W/work/dist"; cp -a "$W/dist" "$W/work/dist"
  rsync -a --delete --exclude /target --exclude /dist --exclude /.git "$repo/" "$W/work/src/"
  local t0=$SECONDS rc=0
  ct debian:12 "bash /work/src/packaging/qt/smoke.sh /work/dist /work/src /work/out" || rc=$?
  rm -rf "$W/out"; cp -a "$W/work/out" "$W/out"
  echo "SMOKE_SECONDS=$((SECONDS - t0))"
  local py=(python3); command -v python3 >/dev/null || py=(nix shell nixpkgs#python3 -c python3)
  "${py[@]}" "$repo/packaging/qt/shot-check.py" "$W/out/wave-software.png" \
    "$W/out/wave-gl.png" "$W/out/wave-vulkan.png" || rc=1
  return "$rc"
}

case ${1:-all} in
  build) build ;; smoke) smoke ;; all) build; smoke ;;
  # sh <image> <cmd>: a command in the image (debugging; /work/src is the last synced tree).
  sh) ct "${2:?image}" "${3:?command}" ;;
  clean) chmod -R u+w "$W" 2>/dev/null || true; rm -rf "$W" /tmp/qtd-run ;;
  *) echo "usage: qt-dist.sh {build|smoke|all|clean}" >&2; exit 2 ;;
esac
