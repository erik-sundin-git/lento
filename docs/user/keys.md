<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Keys

Press `?` in the window or in `lento play` for the key list built into the program.
Letters are shown in capitals but are typed without `Shift` unless `Shift` is written.

## Window (`lento-gui`)

### Transport
| Keys | Action |
|---|---|
| `Space` / `PgDn` | play / pause |
| `Enter` / `PgUp` | play from last start |
| `Shift+Enter` | play from loop A |
| `Home` / `End` | song start / end |
| `Left` / `Right` | seek 2 s, or nudge 10 ms (a selected loop edge) |
| `Shift+Left` / `Shift+Right` | seek 10 s, or nudge 100 ms |
| `Ctrl+Left` / `Ctrl+Right` | nudge 1 ms |

### Loop
| Keys | Action |
|---|---|
| `[` / `]` | set A / B at the playhead |
| `L` | loop on / off |
| `Tab` | select A, B, loop, none |
| `1`-`9` | recall saved loop |
| `0` | clear loop |
| `Ctrl+L` | save the loop |
| `C` | count-in on / off |
| `T` | trainer start / stop |

### Markers
| Keys | Action |
|---|---|
| `M` | add marker |
| `,` / `.` | previous / next marker |
| `Ctrl+1`-`Ctrl+9` | jump to marker |

### Speed and pitch
| Keys | Action |
|---|---|
| `-` / `=` | speed -5 / +5 points |
| `Shift+-` / `Shift+=` | speed -1 / +1 point |
| `Ctrl+0` | speed 100% |
| `U` / `I` | speed 50% / 75% toggle |
| `Down` / `Up` | pitch -1 / +1 semitone |
| `Shift+Down` / `Shift+Up` | pitch -5 / +5 cents |
| `Ctrl+Up` | reset pitch |
| `Y` | pitch off / back on |

### EQ and mix
| Keys | Action |
|---|---|
| `B` | process bypass on / off |
| `E` | EQ bypass on / off |
| `K` | channel mode: next |
| `Alt+Up` / `Alt+Down` | volume +1 / -1 dB |
| `Alt+Left` / `Alt+Right` | balance -10 / +10 |
| `Alt+1`-`Alt+9`, `Alt+0` | EQ preset slot 1-10 |
| `Ctrl+Alt+1`-`Ctrl+Alt+9`, `Ctrl+Alt+0` | store the EQ in slot 1-10 |
| `Ctrl+Shift+R` | reset song settings |

### Window
| Keys | Action |
|---|---|
| `Z` / `Shift+Z` | zoom to loop / to song |
| `Ctrl+=` / `Ctrl+-` | zoom in / out around the playhead |
| `F` | follow playhead on / off |
| `Ctrl+O` | open file |
| `Ctrl+S` | save session |
| `Ctrl+,` | settings |
| `Ctrl+B` | library sidebar on / off |
| `Ctrl+D` | drawer on / off |
| `Ctrl+T` | trainer strip on / off |
| `Ctrl+N` / `Ctrl+P` | next / previous playlist track |
| `Ctrl+Z` / `Ctrl+Shift+Z` | undo / redo loop edit |
| `Ctrl+Enter` | trainer: confirm a clean pass |
| `Ctrl+E` | export panel |
| `?` | help |
| `F11` | stage mode on / off |
| `Esc` | leave stage mode |

### Menus
The menu bar repeats these actions with their keys shown beside them.
- **File:** Open..., Save session, Export..., Settings...
- **Edit:** Set A, Set B, Clear loop, Save loop, Add marker, Previous / Next marker, Undo / Redo
  loop edit.
- **View:** Library sidebar, Drawer, Trainer strip, Zoom in / out / to song / to loop, Follow
  playhead.
- **Playback:** Play / pause, Play from last start, Play from loop A, Go to start / end, Back /
  Forward 2 s, Loop on / off, Count-in on / off, Trainer start / stop, Speed 100%, Reset pitch.
- **Help:** Keyboard shortcuts.

## Terminal player (`lento play`)
Keys that are not letters work as in the window. Terminals rarely send `Ctrl+digit`, so
`Alt+1`-`Alt+9` jump to markers. `Ctrl+C` or `q` quits.

### Transport and navigation
| Keys | Action |
|---|---|
| `Space` / `PgDn` | play / pause |
| `Enter` / `PgUp` | play from last start |
| `Shift+Enter` / `a` | play from loop A |
| `Home` / `End` | song start / end |
| `Left` / `Right` | seek -2 / +2 s |
| `Shift+Left` / `Shift+Right` | seek -10 / +10 s |
| `Alt+Left` / `Alt+Right` | nudge -1 / +1 ms |
| `g` | go to a time (prompt) |
| `Ctrl+N` / `Ctrl+P` | next / previous playlist track |
| `s` | save the session |
| `q` / `Ctrl+C` | quit |
| `?` | help |

### Loop and markers
| Keys | Action |
|---|---|
| `[` / `]` | set A / B at the playhead |
| `{` / `}` | type A / B as a time (prompt) |
| `l` | loop on / off |
| `0` | clear loop |
| `1`-`9` | recall saved loop |
| `Shift+S` / `Ctrl+L` | save the loop |
| `;` / `'` | previous / next saved loop |
| `Shift+W` / `Shift+X` | rename / delete the saved loop |
| `Tab` | select A, B, loop, none |
| `h` / `Shift+H` | halve / double the loop |
| `Shift+N` | loop N beats from A (prompt) |
| `o` | move the loop by beats, bars or seconds (prompt) |
| `m` | add marker |
| `Shift+M` | add a named marker (prompt) |
| `,` / `.` | previous / next marker |
| `Alt+1`-`Alt+9` | jump to marker |
| `x` | delete marker |
| `w` / `v` | rename / move marker (prompt) |

### Tempo, count-in and trainer
| Keys | Action |
|---|---|
| `p` | tap the tempo |
| `Shift+P` | type the BPM (prompt) |
| `(` / `)` | halve / double the BPM |
| `d` | set the downbeat here |
| `n` | snap loops to the grid on / off |
| `Shift+D` | clear the tempo grid |
| `c` | practice settings (prompt: pre-roll, gap, count-in, beats, every) |
| `Shift+C` | count-in on / off |
| `t` | trainer settings (prompt: `START TARGET STEP EVERY`) |
| `Shift+T` | trainer start / stop |

### Speed and pitch
| Keys | Action |
|---|---|
| `-` / `=` (or `+`) | speed -5 / +5 points |
| `<` / `>` | speed -1 / +1 point |
| `r` | speed 100% |
| `Up` / `Down` | pitch +1 / -1 semitone |
| `Shift+Up` / `Shift+Down` | pitch +5 / -5 cents |
| `Shift+R` / `Ctrl+Up` | reset pitch |
| `u` / `i` | speed 50% / 75% toggle |
| `y` | pitch off / back on |
| `Shift+Y` | reset the song's settings |
| `Ctrl+0` / `Alt+0` | speed 100% |

### EQ and mix
| Keys | Action |
|---|---|
| `b` | process bypass on / off |
| `e` | EQ bypass on / off |
| `k` | channel mode: next |
| `z` / `Shift+Z` | volume -1 / +1 dB |
| `j` / `Shift+J` | balance -10 / +10 |
| `!` `@` `#` `$` `%` `^` | the six built-in EQ presets |

### Stem mixer (after `f`)
| Keys | Action |
|---|---|
| `f` / `Esc` | mixer on / off |
| `Left` / `Right` | previous / next stem |
| `Up` / `Down` | stem level +1 / -1 dB |
| `m` / `s` | mute / solo |
| `0` | reset the mix |
| `1`-`9` | stem preset |

In a prompt, type the text, `Enter` accepts it, `Esc` cancels.
