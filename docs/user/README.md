<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Lento user guide

Lento is practice software for musicians. It slows a song down or speeds it up without changing
the pitch, shifts the pitch, loops a passage, sets markers, ramps the speed with a trainer,
has a ten-band EQ and exports what you hear. It comes as a window program (`lento-gui`) and a
command-line program (`lento`) that share one engine.

## Pages
| Page | What it covers |
|---|---|
| [install.md](install.md) | Getting Lento: release tarball, Nix flake (Flathub and AUR later) |
| [first-song.md](first-song.md) | Open a song, play it, change speed and pitch |
| [loops-and-markers.md](loops-and-markers.md) | A-B loops, saved loops, markers, count-in |
| [trainer.md](trainer.md) | The speed trainer |
| [eq.md](eq.md) | EQ, volume, balance, channel mode |
| [stems.md](stems.md) | Split a song into vocals, drums, bass and other, then mix them |
| [export.md](export.md) | Export the result as WAV, FLAC, Ogg, Opus or MP3 |
| [keys.md](keys.md) | All keys: the window and `lento play` |
| [config.md](config.md) | The config file, environment variables and where files live |

The window key table in [keys.md](keys.md) comes from the same source as the in-app help
(press `?` in the window).

Man pages for `lento` and each subcommand ship in the release tarball (`man -l man/man1/lento.1`).

Lento is free software under the GPL-3.0-or-later. The only network use is the one-time
download of the stem model, and only when you ask for it.
