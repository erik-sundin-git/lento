# Lento

Lento is an open-source practice tool for musicians. It slows a song down (or speeds it up) without changing the pitch, so you can learn a hard passage at your own pace. It also shifts pitch, plays A-B loops, sets markers, has a speed trainer and an EQ, separates a song into stems, and exports your practice version to a file.

It comes as a window program (`lento-gui`) and a command-line program (`lento`) that share one engine. Linux first; macOS and Windows later.

## Features
- Slow down or speed up without changing pitch
- Pitch shift in semitones and cents
- A-B loops with smooth loop points, and named markers
- Speed trainer: start slow and step up on each pass of a loop
- Equaliser
- Stem separation (vocals, drums, bass, other) with a mixer, using a model you download on request
- Export with your speed, pitch and EQ applied
- Sessions remember your loops, markers and settings per song
- Terminal player and batch rendering in the `lento` CLI

## Screenshots
<!-- screenshots: taken for M6-09b before rc1 -->
<!-- Screenshot (packaging/linux/screenshots/main.png) comes in late M7 (owner, 2026-12-17). -->

## Install
- **AUR**: coming with 1.0. **Flathub**: later.
- **Release tarball**: download `lento-<version>-linux-x86_64.tar.gz` and `SHA256SUMS` from the releases page, check it with `sha256sum --ignore-missing -c SHA256SUMS`, unpack it and run `lento-gui` or `lento`.
- **Nix**: `nix run github:erik-sundin-git/lento#lento-gui` (or `#lento` for the CLI).

More detail in [docs/user/install.md](docs/user/install.md).

## Quick start
Window: run `lento-gui`, then open or drop in a song. Set the speed, pick a loop, play.

Terminal:
```sh
lento play song.flac                                # terminal player
lento render in.wav -o out.wav --speed 70%          # write a slowed copy
```

## Documentation
- [User guide](docs/user/README.md)
- [Architecture for developers](docs/dev/)
- [Changelog](CHANGELOG.md)

## Contributing
Contributions are welcome: see [CONTRIBUTING.md](CONTRIBUTING.md). Contributions need a signed [contributor licence agreement](docs/legal/CLA.md) (CLA) before they can be merged.

## Development
```sh
nix develop            # toolchain + native libs
cargo xtask check      # fmt, clippy, tests, licence and naming checks
```

## Licence
GPL-3.0-or-later. See [LICENSE](LICENSE); third-party notices are in the release tarball.
