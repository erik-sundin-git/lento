<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Stems

Stem splitting separates a song into parts (vocals, drums, bass, other) so you can mute the
part you play, or solo one to hear it better. It runs on your computer.

## First time: get the model
The built-in model (`htdemucs`) is downloaded once, when you ask for it, and needs the network.
It is stored in `$XDG_DATA_HOME/lento/models/` (usually `~/.local/share/lento/models/`).
- Window: in the drawer's stems tab press **Download model** when it is offered.
- Terminal: `lento stems download`. `lento stems models` lists the models and whether each is
  downloaded.

## Split a song
- Window: open a song, then in the stems tab press **Split stems**. A progress bar shows the
  work; **Cancel** stops it.
- Terminal: `lento stems split song.flac` (`--force` splits again even when cached;
  `--model <name>` picks another model than the default `htdemucs`, see `lento stems models`).

Splitting takes a while; the result is cached in `$XDG_CACHE_HOME/lento/stems/`
(usually `~/.cache/lento/stems/`), so the next time it is instant. `lento stems list song.flac`
shows what is cached. You can use another engine with `--backend demucs` or
`--backend audio-separator` if that tool is on your `PATH`.

## Mix the stems
Once split, the tab becomes a mixer with one row per stem: **M** mutes it, **S** solos it, a
fader sets its level, **Reset** puts everything back, and preset buttons (for example "no bass",
"bass only", "no drums", "drums + bass") set a mix in one click. Speed, pitch, loops and the
trainer work as usual on the mix.

Terminal player: `f` turns the mixer on and off (`Esc` also leaves it). While it is on:

| Key | Effect |
|---|---|
| `Left` / `Right` | previous / next stem |
| `Up` / `Down` | level +1 / -1 dB |
| `m` / `s` | mute / solo |
| `0` | reset the mix |
| `1`-`9` | stem preset |

## Export a stem mix
`lento render song.flac -o out.wav --stems "bass=off,drums=-6dB,vocals=solo"` renders a mix of
the cached stems. In the window, export uses the mix that is set (see [export](export.md)).
