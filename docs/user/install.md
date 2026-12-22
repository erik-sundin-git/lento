<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Install

Lento runs on Linux first. macOS and Windows come later.

## Flathub (later)
A Flatpak on Flathub is planned for a later release. It is not published yet.

## Release tarball
Each release on the project's releases page carries:
- `lento-<version>-linux-x86_64.tar.gz`: the `lento` and `lento-gui` binaries, licence and
  third-party notices;
- `lento-gui-qt-<version>-linux-x86_64.tar.gz`: the new Qt window program (preview, see below)
  with its own copy of Qt;
- `lento-<version>-src.tar.gz`: the full source with all vendored crates, as the GPL requires;
- `lento-gui-qt-<version>-qt-src.tar`: the source of the bundled Qt (LGPL);
- `lento-<version>.cdx.json`, `lento-gui-qt-<version>.cdx.json`: software bills of materials;
- `SHA256SUMS`: checksums of the files above.

1. Download the binary tarball and `SHA256SUMS`, then check it:
   `sha256sum --ignore-missing -c SHA256SUMS`.
2. Unpack it and run `lento-gui` (window) or `lento` (terminal). Put them on your `PATH` if
   you like.

Requirements: x86_64 Linux with glibc 2.35 or newer (Ubuntu 22.04, Debian 12, Fedora 36 and
later) and ALSA (`libasound2`). The tarball talks to ALSA, or to a PulseAudio server
directly; it has no native PipeWire output. On a PipeWire system sound plays through
PipeWire's PulseAudio server (`pipewire-pulse`) or its ALSA plugin (`pipewire-alsa`); most
distributions install one of them by default. The Nix flake build uses PipeWire directly.

### Qt window program (preview)
`lento-gui-qt-<version>-linux-x86_64.tar.gz` holds the Qt 6 version of the window program
that will replace `lento-gui`. Unpack it and run `./lento-gui-qt` (a small launcher script
that starts `bin/lento-gui-qt` with the Qt in `lib/`, `plugins/` and `qml/`). It needs the
same glibc and sound setup as above, plus the X11/Wayland, OpenGL, font and D-Bus libraries
that every desktop installs. On a minimal Debian 12 or Ubuntu 22.04 system install:
```
sudo apt install libasound2 libdbus-1-3 libegl1 libfontconfig1 libfreetype6 libgl1 \
  libglib2.0-0 libgssapi-krb5-2 libopengl0 libwayland-client0 libwayland-cursor0 \
  libwayland-egl1 libx11-6 libx11-xcb1 libxcb-cursor0 libxcb-glx0 libxcb-icccm4 \
  libxcb-image0 libxcb-keysyms1 libxcb-randr0 libxcb-render-util0 libxcb-render0 \
  libxcb-shape0 libxcb-shm0 libxcb-sync1 libxcb-util1 libxcb-xfixes0 libxcb-xinput0 \
  libxcb-xkb1 libxcb1 libsm6 libice6 libzstd1 libbrotli1 libxkbcommon-x11-0 libxkbcommon0 \
  fonts-dejavu-core
```
(`libxcb-cursor0` is the one most often missing.) The bundled Qt draws its own Fusion style
with your desktop's colours, not the native KDE or GNOME look; `LENTO_QT_STYLE=Basic` picks
the plain style. File dialogs go through the desktop portal when one runs. The Qt licence
and the bundled libraries' licences are in `THIRD-PARTY.txt` and `licenses/`.

## Nix flake
From a checkout of the repository:
```
nix run .#lento-gui     # the window program
nix run .#lento         # the command-line program
nix build               # both, in ./result/bin
```
The flake wraps the binaries with the libraries the window needs.

## AUR (later)
An Arch User Repository package is planned for a later release. It is not published yet.

## Check it works
```
lento --version
lento play song.flac      # terminal player; needs an audio device
```
If no sound comes out, choose the output device in Settings (window) or pass
`--device <NAME>` to `lento play`; see [config.md](config.md).
