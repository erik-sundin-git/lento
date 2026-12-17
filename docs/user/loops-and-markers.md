<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Loops and markers

## A-B loop
1. Play to the start of the passage and press `[` to set **A**.
2. Play to its end and press `]` to set **B**.
3. Press `L` to switch the loop on or off.

The loop wraps without a click: Lento crossfades the join (5 to 20 ms, Settings > Playback >
Loop crossfade) and does not restart the time-stretcher at the wrap.

More loop keys:
- `Shift+Enter` plays from A. `0` clears the loop.
- `Tab` selects A, B, the whole loop or nothing. `Left` / `Right` then nudge the selection
  (10 ms; `Shift` 100 ms; `Ctrl` 1 ms; the 10 ms step is Settings > Playback > Nudge step).
- `Ctrl+Z` / `Ctrl+Shift+Z` undo and redo loop edits.
- `Z` zooms the waveform to the loop, `Shift+Z` to the whole song, `Ctrl+=` / `Ctrl+-` zoom
  around the playhead, `F` makes the view follow the playhead.

## Saved loops
`Ctrl+L` saves the current loop. Keys `1` to `9` recall saved loops 1 to 9. In the terminal
player, `S` saves, `;` and `'` step through the saved loops, `W` renames and `X` deletes one.

## Count-in and pre-roll
`C` switches the count-in on or off. Settings > Playback sets the count-in (0 to 8 beats), the
pre-roll (seconds before A, 0 to 10) and "Rewind on stop" (seconds to go back when you stop).
The count-in follows the song's tempo. Set it from the command line with
`--bpm 96 --downbeat 1.2`, or in the terminal player with `P` (type the BPM) or `p` (tap),
`d` (downbeat here) and `n` (snap loops to the grid).

## Markers
- `M` adds a marker at the playhead.
- `,` and `.` jump to the previous and next marker.
- `Ctrl+1` to `Ctrl+9` jump to marker 1 to 9 (in a terminal, `Alt+1` to `Alt+9`).
- Terminal player: `Shift+M` adds a named marker; `x` deletes a marker, `w` renames
  one and `v` moves one.

Loops and markers have names you can use on the command line: `--loop @chorus`,
`--start @verse`. Share them with `lento session export song.mp3 > pack.json` and
`lento session import song.mp3 pack.json`.

## Terminal loop helpers
`h` halves the loop, `Shift+H` doubles it, `Shift+N` sets its length in beats, `o` moves it by
beats, bars or seconds, `{` and `}` type A and B as times, `g` goes to a time.
