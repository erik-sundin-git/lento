<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Install

Lento runs on Linux first. macOS and Windows come later.

## Flathub (later)
A Flatpak on Flathub is planned for a later release. It is not published yet.

## Release tarball
Each release on the project's releases page carries:
- `lento-<version>-linux-x86_64.tar.gz`: the `lento` and `lento-gui` binaries, licence and
  third-party notices;
- `lento-<version>-src.tar.gz`: the full source with all vendored crates, as the GPL requires;
- `lento-<version>.cdx.json`: a software bill of materials;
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
