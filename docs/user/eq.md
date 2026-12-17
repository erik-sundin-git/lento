<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# EQ and mix

## EQ
Lento has a ten-band EQ with a preamp (-12 to +6 dB). `E` switches the EQ on and off without
losing your settings; `B` bypasses all processing (speed, pitch, EQ) so you can hear the
original.

### Presets
Built-in presets: `flat`, `bass-boost`, `bass-cut`, `guitar-presence`, `vocal-cut`,
`bass-focus`.

- Window: `Alt+1` to `Alt+9`, `Alt+0` recall preset slots 1 to 10. `Ctrl+Alt+1` to
  `Ctrl+Alt+0` store the current EQ in that slot.
- Terminal player: `!` `@` `#` `$` `%` `^` pick the six built-in presets.
- Your own presets live in the config file under `[eq.presets.<key>]`; see
  [config.md](config.md). Slots are the keys `"1"` to `"10"`.

From the command line:
```
lento render in.flac -o out.flac --eq "60:+3,1k:-2" --preamp -2
lento render in.flac -o out.flac --eq-preset bass-boost
```
`--eq` picks the nearest of the ten bands for each frequency.

## Volume, balance and channels
| Window key | Effect |
|---|---|
| `Alt+Up` / `Alt+Down` | volume +1 / -1 dB |
| `Alt+Left` / `Alt+Right` | balance -10 / +10 |
| `K` | next channel mode |

Channel modes: stereo, left, right, mono, swap, invert (`--channel` on the command line).
Practising one side of a stereo mix is the usual use of *left* and *right*.

Terminal player: `z` / `Shift+Z` volume -1 / +1 dB, `j` / `Shift+J` balance -10 / +10,
`k` channel mode, `b` and `e` as above, `y` pitch off and on, `Shift+Y` reset the song's
settings.

Volume is not applied to an export unless you tick "Apply volume to export"; see
[export](export.md).
