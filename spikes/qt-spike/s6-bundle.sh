#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# S6: build the Qt spike against an aqtinstall Qt 6.8.3 in ubuntu:22.04, bundle it with its own
# Qt libs/plugins/qml, run the tarball in a clean debian:12 (offscreen, xcb under Xvfb, Wayland
# under weston --backend=headless-backend.so). Runs ON THE VPS (take ~/vps.lock around it: `flock ~/vps.lock
# ./s6-bundle.sh all`). Usage: s6-bundle.sh {rootfs|build|test|all|clean}; WORK=~/s6 (default).
#
# No Podman run: the vps has no newuidmap (no setuid helper, no sudo), so rootless Podman can only
# map one id (dpkg's chown-to-adm of its log fails there: `dpkg --configure -a` afterwards fixes it). Podman is used only to pull and `export` the two images (vfs, `unshare -Urm`); the
# "containers" are bubblewrap sandboxes (single-id user namespace, uid 0, own rootfs) over those
# rootfs trees. apt needs `APT::Sandbox::User=root` there. Same file contents as a container.
set -euo pipefail
W=${WORK:-$HOME/s6}; SPIKE=$(cd "$(dirname "$0")" && pwd); mkdir -p "$W"
QT=6.8.3; PM="nix shell nixpkgs#podman nixpkgs#crun -c unshare -Urm podman --root $W/pm --runroot /tmp/s6-run --tmpdir /tmp/s6-run/tmp --cgroup-manager=cgroupfs --events-backend=file --runtime-flag root=/tmp/s6-run/crun --storage-driver vfs --storage-opt vfs.ignore_chown_errors=true"

# ct <rootfs-dir> <cmd...>: run in the rootfs as uid 0 with network and $W bound at /work.
ct() { local r=$1; shift
  nix shell nixpkgs#bubblewrap -c bwrap --unshare-user --uid 0 --gid 0 --unshare-pid --unshare-ipc \
    --bind "$r" / --dev /dev --proc /proc --tmpfs /tmp --tmpfs /run --bind "$W/work" /work \
    --ro-bind /etc/resolv.conf /etc/resolv.conf --setenv HOME /root --setenv DEBIAN_FRONTEND noninteractive \
    --setenv PATH /root/.cargo/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin "$@"; }
APT='apt-get -o APT::Sandbox::User=root -qq'

rootfs() { mkdir -p /tmp/s6-run/tmp "$W/work"
  for i in ubuntu:22.04 debian:12; do local n=${i%%:*}; [ -d "$W/rf-$n/bin" ] && continue
    $PM rm -f "s6-$n" >/dev/null 2>&1 || true
    $PM create --name "s6-$n" "docker.io/library/$i" >/dev/null; mkdir -p "$W/rf-$n"
    $PM export "s6-$n" | tar -x -C "$W/rf-$n"; $PM rm "s6-$n" >/dev/null; done; }

build() { mkdir -p "$W/work"; rm -rf "$W/work/spike"; rsync -a --exclude target "$SPIKE/" "$W/work/spike/"
  # S6_NO_FOCUS_TAB=1: drop `activeFocusOnTab` (Qt 6.8.3 rejects it on the cxx-qt type, see REPORT S6)
  [ -z "${S6_NO_FOCUS_TAB:-}" ] || sed -i "/activeFocusOnTab/d" "$W/work/spike/qml/main.qml"
  local t0=$SECONDS
  ct "$W/rf-ubuntu" bash -ec "
    $APT update; $APT install -y --no-install-recommends ca-certificates curl build-essential pkg-config python3-pip patchelf \
      libgl1-mesa-dev libxkbcommon-dev libfontconfig1-dev libglib2.0-0 libegl1 >/dev/null || dpkg --configure -a
    [ -d /work/qt/$QT ] || { pip install -q aqtinstall; aqt install-qt linux desktop $QT linux_gcc_64 -m qtshadertools -O /work/qt; }
    [ -x /root/.cargo/bin/cargo ] || curl -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal >/dev/null
    Q=/work/qt/$QT/gcc_64; cd /work/spike
    QMAKE=\$Q/bin/qmake CARGO_TARGET_DIR=/work/target cargo build --release 2>&1 | tail -3
    B=/work/bundle; rm -rf \$B; mkdir -p \$B/plugins \$B/qml/QtQuick/Controls; cp /work/target/release/qt-spike \$B/
    cp -a \$Q/lib \$B/lib; rm -rf \$B/lib/{cmake,pkgconfig,metatypes,objects-Release} \$B/lib/*.a \$B/lib/*.prl
    for p in platforms xcbglintegrations imageformats platforminputcontexts wayland-decoration-client wayland-graphics-integration-client wayland-shell-integration iconengines tls; do
      [ -d \$Q/plugins/\$p ] && cp -a \$Q/plugins/\$p \$B/plugins/; done
    for m in QtQuick QtQml QtQuick.2 Qt; do [ -d \$Q/qml/\$m ] && cp -a \$Q/qml/\$m \$B/qml/; done
    cp -a \$Q/qml/QtCore \$Q/qml/QtQml \$Q/qml/QtQuick \$B/qml/ 2>/dev/null || true
    rm -rf \$B/qml/QtQuick/Controls/{Material,Universal,Imagine,FluentWinUI3,iOS,macOS,Windows} \$B/qml/QtQuick/NativeStyle \$B/qml/QtQuick/Scene3D \$B/qml/QtQuick/Pdf
    # Qt's own libs find each other via \$ORIGIN (aqt builds use RPATH \$ORIGIN/../lib); fix all.
    patchelf --set-rpath '\$ORIGIN/lib' \$B/qt-spike
    for f in \$B/lib/*.so*; do [ -L \$f ] || patchelf --set-rpath '\$ORIGIN' \$f 2>/dev/null || true; done
    for f in \$(find \$B/plugins \$B/qml -name '*.so'); do patchelf --set-rpath '\$ORIGIN/../../lib:\$ORIGIN/../../../lib:\$ORIGIN/../../../../lib:\$ORIGIN/../../../../../lib' \$f 2>/dev/null || true; done
    printf '[Paths]\nPlugins = plugins\nQml2Imports = qml\n' > \$B/qt.conf
    rm -f /work/bundle.tar.gz; tar czf /work/bundle.tar.gz -C /work bundle"
  echo "BUILD_SECONDS=$((SECONDS-t0)) (incl. Qt download + rustup on a cold run)"
  echo "BUNDLE_DU=$(du -sh "$W/work/bundle" | cut -f1) TARBALL_BYTES=$(wc -c < "$W/work/bundle.tar.gz")"; }

# Only what an end user's debian:12 desktop has: X client libs + fonts + GL loader.
RUNLIBS=${RUNLIBS:-"libxkbcommon-x11-0 libxcb-cursor0 libxcb-icccm4 libxcb-image0 libxcb-keysyms1 libxcb-render-util0 libxcb-xinerama0 libxcb-xkb1 libxcb-shape0 libxcb-randr0 libxcb-sync1 libxcb-xfixes0 libegl1 libgl1 libfontconfig1 fonts-dejavu-core libglib2.0-0 libdbus-1-3 libgssapi-krb5-2"}
t() { local name=$1; shift; local out; out=$(ct "$W/rf-debian" bash -c "cd /tmp/bundle && $*" 2>&1 | tail -4) && echo "RUN $name: PASS" || echo "RUN $name: FAIL"; echo "$out" | sed 's/^/    /'; }
test_() { rm -rf "$W/work/t"; mkdir -p "$W/work/t"
  ct "$W/rf-debian" bash -ec "$APT update; $APT install -y --no-install-recommends $RUNLIBS xvfb xauth weston libwayland-client0 libwayland-cursor0 libwayland-egl1 libxkbcommon0 >/dev/null 2>&1 || dpkg --configure -a >/dev/null; tar xzf /work/bundle.tar.gz -C /tmp"
  ct "$W/rf-debian" bash -c "tar xzf /work/bundle.tar.gz -C /tmp; cd /tmp/bundle; for f in qt-spike \$(find lib plugins qml -name \"*.so*\" -type f); do ldd \$f 2>/dev/null; done | grep \"not found\" | sort -u" | sed "s/^/UNRESOLVED: /"
  # (each ct is a fresh /tmp, so each run re-extracts; the apt layer persists in the rootfs)
  local x='tar xzf /work/bundle.tar.gz -C /tmp; cd /tmp/bundle; export XDG_RUNTIME_DIR=/tmp/xdg QT_QUICK_BACKEND=software QT_QUICK_CONTROLS_STYLE=Fusion; mkdir -m700 -p $XDG_RUNTIME_DIR; ldd ./qt-spike | grep "not found" || true'
  ct "$W/rf-debian" bash -c "$x; QT_QPA_PLATFORM=offscreen timeout 120 ./qt-spike shot /work/t/offscreen.png" >"$W/work/t/a.log" 2>&1 && echo "RUN a offscreen: PASS" || { echo "RUN a offscreen: FAIL"; tail -5 "$W/work/t/a.log"; }
  ct "$W/rf-debian" bash -c "$x; QT_QPA_PLATFORM=xcb timeout 120 xvfb-run -a -s '-screen 0 1280x800x24' ./qt-spike shot /work/t/xcb.png" >"$W/work/t/b.log" 2>&1 && echo "RUN b xcb/Xvfb: PASS" || { echo "RUN b xcb/Xvfb: FAIL"; tail -5 "$W/work/t/b.log"; }
  ct "$W/rf-debian" bash -c "$x; weston --backend=headless-backend.so-backend.so --socket=wl-s6 --width=1280 --height=800 >/tmp/weston.log 2>&1 & sleep 3; WAYLAND_DISPLAY=wl-s6 QT_QPA_PLATFORM=wayland timeout 120 ./qt-spike shot /work/t/wayland.png" >"$W/work/t/c.log" 2>&1 && echo "RUN c wayland/weston: PASS" || { echo "RUN c wayland/weston: FAIL"; tail -5 "$W/work/t/c.log"; }
  ls -l "$W/work/t"/*.png 2>&1 | awk '{print $5, $9}'; }

case ${1:-all} in rootfs) rootfs;; build) build;; test) test_;; all) rootfs; build; test_;;
  clean) chmod -R u+w "$W" 2>/dev/null; rm -rf "$W" /tmp/s6-run;; *) echo usage; exit 2;; esac
