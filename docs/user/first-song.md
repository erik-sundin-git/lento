<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Your first song

## Open and play
- Window: `Ctrl+O` (File > Open...), or start `lento-gui song.mp3`.
- Terminal: `lento play song.mp3`.

Press `Space` (or `PgDn`) to play and pause. `Left` / `Right` seek 2 seconds,
`Shift+Left` / `Shift+Right` seek 10. `Home` and `End` go to the start and end.
`Enter` (or `PgUp`) plays again from the last place you started.

The encoder's silence at the start of a file (MP3 and similar) is removed, so times match
the music.

## Slow it down
Speed is a percentage of the original; the pitch stays where it was.

| Key | Effect |
|---|---|
| `-` / `=` | speed -5 / +5 points |
| `Shift+-` / `Shift+=` | speed -1 / +1 point |
| `U` / `I` | speed 50% / 75% toggle |
| `Ctrl+0` | back to 100% |

## Change the pitch
`Up` / `Down` shift one semitone, `Shift+Up` / `Shift+Down` five cents. `Ctrl+Up` resets the
pitch; `Y` switches pitch shifting off and back on.

## It remembers
Lento keeps a session for each file: speed, pitch, loops, markers, EQ and volume come back
the next time you open the song. `Ctrl+S` saves it now. `Ctrl+Shift+R` resets the song's
speed, pitch, volume, balance, channel mode and EQ (loops and markers stay).

From the terminal:
```
lento session show song.mp3
lento session set song.mp3 speed=70% pitch=-2
lento session reset song.mp3          # --all deletes the whole session
```

## Quality
Settings > Playback > Quality: **Best** (default) or **Fast** (less CPU). On the command line
use `--quality best|fast`.

## Several songs
`lento play --playlist list.m3u` plays an `.m3u` / `.m3u8` playlist. `Ctrl+N` / `Ctrl+P` go to
the next and previous track.

Next: [loops and markers](loops-and-markers.md).
