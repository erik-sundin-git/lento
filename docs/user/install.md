<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Install

Lento runs on Linux first. macOS and Windows come later.

## Flathub (coming with 1.0)
A Flatpak on Flathub is planned for the 1.0 release. It is not published yet.

## Release tarball
Each release has a tarball with the `lento` and `lento-gui` binaries and a desktop entry.
1. Download it from the releases page of the project repository.
2. Unpack it and run `lento-gui` (window) or `lento` (terminal). Put them on your `PATH` if
   you like.

Each release also ships the full source as a tarball, as the GPL requires.

## Nix flake
From a checkout of the repository:
```
nix run .#lento-gui     # the window program
nix run .#lento         # the command-line program
nix build               # both, in ./result/bin
```
The flake wraps the binaries with the libraries the window needs.

## AUR (coming with 1.0)
An Arch User Repository package is planned for 1.0. It is not published yet.

## Check it works
```
lento --version
lento play song.flac      # terminal player; needs an audio device
```
If no sound comes out, choose the output device in Settings (window) or pass
`--device <NAME>` to `lento play`; see [config.md](config.md).
