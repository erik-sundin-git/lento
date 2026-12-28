# GUI: `lento-gui`

The desktop app is built around the loop and the trainer, not the file. Hands are usually on an instrument, so every frequent action is one key, one pedal or one large target. The visual identity (layout, colours, a circular speed dial, an amber accent) is our own.

## Window regions

### SPEC-GUI-001 [MVP] Main window regions
From top to bottom:
1. **Header bar:** song title, recall buttons for loop slots 1–9. [v1] Open, recent files and settings are in the menu bar.
2. **Overview strip:** the whole song as a small waveform, with markers, named loops, the active loop and a box showing the detail view's extent. Always visible.
3. **Detail waveform:** zoomable and scrollable, with playhead, loop shading with A and B flags, pre-roll zone, and marker flags with labels.
4. **Transport deck:** go to start, back, play/pause, forward, go to end, loop toggle, count-in toggle, and a large time readout (`m:ss.fff / duration`).
5. **Practice controls:** speed (circular dial with ± buttons and 50/75/100% quick buttons), pitch semitones, pitch cents, and a trainer card (start → target, step, progress).
6. **Status line:** audio device, sample rate, output latency, CPU use, quality mode.

[v1] A collapsible **library sidebar** on the left (recent files, playlists; folders after 1.0) and a tabbed **drawer** on the right (Loops & Markers, EQ & Mix, Trainer, Export). Both can be resized by dragging their inner edge, within limits, and keep their width across runs. Right-click on a recent file offers "Add to playlist" with the existing playlists; dragging it onto the playlist section adds it to the open playlist (owner, 2026-12-28). (Owner, 2026-12-21: folders hidden for 1.0.) In MVP, recent files are in the open menu and named loops are in the header; from M4-14b they are under File > Open Recent.

[v1] A **menu bar** above the header bar: File, Edit, View, Playback, Help. Each entry runs a `control` action and shows its keyboard shortcut. There is no icon toolbar.

Criteria:
- AC1: all regions above are present in an 1280×720 window without scrolling.
- AC2: [v1] below 900 px width, the practice controls stack under the waveform and the drawer becomes a bottom sheet; the layout works down to 800×480.
- AC3: [v1] every menu entry runs the same `control` action as its shortcut and shows that shortcut; an action that does not apply now (e.g. no song loaded) is greyed out.

### SPEC-GUI-002 [MVP] Waveform display
- AC1: the overview appears within 2 s for a 5-minute song and fills in progressively while decoding.
- AC2: redraws at 60 fps on a 10-minute song with smooth playhead movement.
- AC3: wheel scrolls; Ctrl+wheel and Ctrl+= / Ctrl+− zoom around the pointer; touchpad pinch zooms. Zoom goes from the whole song down to about 1 ms per pixel.
- AC4: auto-follow keeps the playhead about one third from the left; it pauses while the user drags and resumes on play. One key toggles follow.
- AC5: "zoom to loop" and "zoom to song" actions.
- AC6: the drawn playhead is latency-compensated (`SPEC-PLAY-012`).

### SPEC-GUI-003 [v1] Stage mode
Hides sidebar and drawer and scales waveform, transport and readouts to about 2×. Speed, pitch and time use 32–72 px tabular numerals with the active loop name beside them, readable at 2–3 m. Targets are at least 64 px.

## Key interactions

### SPEC-GUI-010 [MVP] Loop by mouse
- AC1: dragging on the detail waveform creates the temporary loop from the drag start to the drag end, turns looping on and plays from A.
- AC2: a release within 3 px of the press is a click: it seeks only.
- AC3: A and B flags can be dragged by their line or their A/B tab; the pointer shows a resize cursor over them.
- AC4: Shift+drag extends the existing loop to the drag end. Alt+drag pans.
- AC5: edges snap to the tempo grid when one is set (`SPEC-LOOP-031`); [v1] otherwise to markers, then zero crossings within 8 px; holding Ctrl while dragging disables snapping.
- AC6: [v1] Shift-click on two markers makes a loop between them.
- AC7: the transport has **A** and **B** buttons beside Loop; they set A / B at the playhead exactly as `[` / `]` do (same action, same estimated playhead, same rules as `SPEC-LOOP-001`). (Owner, 2026-11-16.)
- AC8: [v1] while looping is off, the loop region and its flags are drawn greyed out (not in the accent colour); a double-click inside the loop region on the detail waveform toggles looping (same action as the Loop button). (Owner, 2026-12-21.)
- AC9: [v1] moving or resizing an existing loop (flag drag, Shift+drag, nudges, typed A/B, halve/double, A to start / B to end, undo) keeps looping on or off as it was; only a new loop turns looping on. (Owner, 2026-12-21.)

### SPEC-GUI-011 [MVP] Value controls
Every speed and pitch control accepts drag, wheel, arrow keys when focused, ± buttons, double-click (reset to default) and typed entry (click the number; any value syntax from `playback.md`). A value differing from its default shows a coloured ring *and* a text badge.

### SPEC-GUI-012 [MVP] Open files
Ctrl+O opens a portal file dialog; files can be dropped on the window; `lento-gui FILE` opens a file. [v1] A second launch with a file opens it in the running instance.

### SPEC-GUI-013 [MVP] Markers and named loops in the window
- AC1: markers show as diamond flags with labels; double-click renames; dragging moves; a context menu deletes.
- AC2: clicking a marker or named loop in the overview seeks there.
- AC3: header slot buttons show the names of loops 1–9; clicking recalls, a context menu renames or deletes.
- AC4: [v1] the Loops & Markers drawer lists all loops and markers with times, editable fields, trainer progress and personal best.

### SPEC-GUI-014 [v1] Panels
EQ & Mix: ten band sliders (`SPEC-DSP-010`), preamp, bypass, preset menu, balance, channel mode, volume, limiter switch with gain-reduction meter. Trainer: the settings of `SPEC-TRAIN-001/002` with Start and Reset. Export: format, range (song / range / loop × N), name and destination.

### SPEC-GUI-015 [MVP] Settings
Output device, buffer size, quality mode, loop crossfade, nudge steps, pre-roll and count-in defaults, playhead offset, theme, UI scale. [v1] Key bindings, MIDI and pedal learn, session storage mode.

## Keyboard

### SPEC-GUI-020 [MVP] Default shortcut map
| Key | Action |
|---|---|
| Space | Play / pause |
| Enter | Play from last start point |
| Shift+Enter | Play from loop A (or song start) |
| Home / End | Go to song start / end |
| ← / → | Seek −/+2 s, or nudge the selected loop point 10 ms |
| Shift+← / → | Seek −/+10 s, or nudge 100 ms |
| Ctrl+← / → | Nudge 1 ms |
| Tab | Select A → B → whole loop → none |
| [ / ] | Set A / B at the playhead |
| L | Loop on / off |
| 1–9 / 0 | Recall loop slot / clear loop |
| Ctrl+L | Save the loop as a named loop |
| Ctrl+Shift+← / → | [v1] Halve / double loop length |
| C | Count-in and pre-roll on / off |
| T | Trainer start / stop |
| Ctrl+Enter | [v1] Trainer: confirm clean pass |
| M | Add marker |
| , / . | Previous / next marker |
| Ctrl+1–9 | Jump to marker n |
| − / = | Speed −/+5 points |
| Shift+− / = | Speed −/+1 point |
| Ctrl+0 | Speed 100% |
| ↓ / ↑ | Pitch −/+1 semitone |
| Shift+↓ / ↑ | Pitch −/+5 cents |
| Ctrl+↑ | Reset pitch |
| B | Process bypass on / off |
| E | [v1] EQ bypass |
| Z / Shift+Z | Zoom to loop / to song |
| F | Follow playhead on / off |
| F11 | [v1] Stage mode |
| Ctrl+B / Ctrl+D | [v1] Library sidebar / drawer |
| Ctrl+O / Ctrl+S | Open file / save session |
| Ctrl+E | [v1] Export |
| Ctrl+, | Settings |
| Ctrl+Z / Ctrl+Shift+Z | [v1] Undo / redo loop and marker edits |
| PageDown / PageUp | Play/pause / play from last start point (page-turner pedals) |
| ? | Shortcut overlay |

- AC1: each binding triggers its action when the main window has focus and no text field is being edited.
- AC2: arrow keys nudge when a loop point is selected (Tab), and seek otherwise.
- AC3: `?` shows an overlay listing the current bindings.
- AC4: [v1] all bindings can be changed (`SPEC-INPUT-010`).

## Look and accessibility

### SPEC-GUI-030 [MVP] Themes and sizes
- AC1: dark (deep grey, not black), light and high-contrast themes; the default follows the desktop colour-scheme setting, and takes its colours from the palette of a Qt platform theme (qt6ct) when one is set, keeping text at 4.5:1 contrast (owner, 2026-12-28).
- AC2: colours come from named tokens; state is never shown by colour alone (loop: tint plus A/B flags; markers: diamond plus label). No red/green pair carries state.
- AC3: primary controls are at least 44 px. UI scale 75–200%, HiDPI aware.
- AC4: no animation except the playhead and trainer progress; reduced-motion settings are honoured.

### SPEC-GUI-031 [v1] Accessibility and language
Screen readers get roles, names and values for all controls, including the waveform, playhead and loop handles (tested with Orca). All UI strings are translatable. A three-step first-run hint ("drag to loop", "set A/B while playing", "try the trainer") can be dismissed for good.

Sources: `docs/research/t4-a1-gui-ux.md` (§1–§5), `docs/research/t4-a3-waveform.md`, `docs/research/t1-a3-stories-scope.md` (S1–S7, P4), `docs/research/t3-a3-platform.md` (portals, accessibility), `PLAN.md` (M3, M4, M6); XDG Desktop Portal (https://flatpak.github.io/xdg-desktop-portal/).
