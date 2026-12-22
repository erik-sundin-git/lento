#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Fetch the pinned Qt for the lento-gui-qt tarball (ADR 0012, amendment Q17) into <dest>:
#   <dest>/qt/<QT_VERSION>/gcc_64   official binaries through aqtinstall (pip, pinned version);
#   <dest>/src/*.tar.xz             the matching Qt source tarballs, checked against sources.sha256.
# Prints the two env lines `cargo xtask dist` reads (LENTO_QT_DIR, LENTO_QT_SRC).
# Used by the release workflow and scripts/qt-dist.sh; needs python3-pip and curl.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
dest=${1:?usage: fetch.sh <dest>}
# shellcheck source=/dev/null
. "$here/bundle.env"
mkdir -p "$dest/src"
if [ ! -x "$dest/qt/$QT_VERSION/gcc_64/bin/qmake" ]; then
  python3 -m pip install -q --user "aqtinstall==$AQT_VERSION" >&2
  # qtshadertools: build-time only (not bundled); qtwayland and qtsvg are part of the base set.
  python3 -m aqt install-qt linux desktop "$QT_VERSION" "$QT_ARCH" -m qtshadertools \
    -O "$dest/qt" >&2
fi
minor=${QT_VERSION%.*}
while read -r sum file; do
  case $sum in ''|'#'*) continue ;; esac
  [ -f "$dest/src/$file" ] || curl -fsSL -o "$dest/src/$file" \
    "https://download.qt.io/archive/qt/$minor/$QT_VERSION/submodules/$file"
  echo "$sum  $dest/src/$file" | sha256sum -c --quiet - >&2
done < "$here/sources.sha256"
echo "LENTO_QT_DIR=$dest/qt/$QT_VERSION/gcc_64"
echo "LENTO_QT_SRC=$dest/src"
