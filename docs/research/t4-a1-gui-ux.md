# T4-A1: GUI UX & Interaction Design

Reference products: Amazing Slow Downer (ASD), Transcribe!, Anytune. Patterns were taken from their public manuals and screenshots only. Nothing about the look is copied.
- **ASD:** speed, pitch and fine-tune sliders; a loop-region list; a 4-band EQ; an "increase speed each loop" option.
- **Transcribe!:** a big zoomable waveform, a marker ruler (section/measure/beat), and a spectrum view.
- **Anytune:** large touch controls, a "Step Trainer" (tempo ramp), and named "Marks".

Our angle is **"practice-first"**. The loop and the trainer are the main objects in the UI, not the file.

## 1. Information architecture

```
Main Window
├─ Header bar: file/song title, open/library toggle, A/B recall pills, settings, theme
├─ Library sidebar (collapsible, left): Recent · Folders · Playlists · per-song saved sessions
├─ Overview strip: whole-song mini waveform + viewport box + markers + loops (always visible)
├─ Detail waveform: zoomable/scrollable, playhead, loop shading, marker flags, beat grid (opt.)
├─ Transport deck: ⏮ ◀◀ ▶/❚❚ ▶▶ ⏭, loop toggle, count-in toggle, time readout (big)
├─ Practice dials: SPEED %, PITCH st, FINE cents, TRAINER card
├─ Right drawer (tabbed, collapsible): Loops & Markers │ EQ & Mix │ Trainer │ Export
└─ Status line: audio device, latency, sample rate, CPU, engine (rubberband etc.)
```

Two layout modes:
- **Desk:** everything is visible.
- **Stage** (F11 or Ctrl+Shift+S): hides the sidebar and drawer. The waveform, transport and dials scale to about 2x.

Narrow windows under 900 px wide stack the dials below the waveform. The drawer becomes a bottom sheet.

## 2. Wireframes

### Main window (Desk mode)

```
┌──────────────────────────────────────────────────────────────────────────────┐
│ ☰ Library │ "Little Wing – take 2.flac"        [A1 Intro][A2 Solo][+]  ⚙ ◐   │
├───────────┬──────────────────────────────────────────────┬───────────────────┤
│ RECENT    │ ▁▂▅▃▂▆▇▅▃▂▁▂▃▅▆▅▃▂▁▂▃▅▇▆▄▂▁ [====viewport===]  │ Loops│Marks│EQ│Tr │
│ • Song A  │ ▲Verse   ▲Chorus      ▲Solo           ▲Outro  │───────────────────│
│ • Song B  ├──────────────────────────────────────────────┤ ★ A1 Intro         │
│ FOLDERS   │ 1:12     1:13      1:14      1:15      1:16  │   0:12.40–0:24.10 │
│ ▸ Jazz    │   ┃░░░░░░░░░░░░░░░░░░░░░░░░░░░░░░┃            │ ▶ A2 Solo  ←act.  │
│ ▸ Rock    │ ▄▆█┃▇▅▃▆█▇▅▃▂▄▆█▇▅▃▂▄▆▇█▅▃▂▄▆█▇▅░┃▃▂▁▂▄       │   1:12.85–1:15.90 │
│ PLAYLISTS │ ▀▜█┃█▛▀▜█▛▀▘▝▀▜█▛▀▘▝▀▜█▛▀▘▝▜█▛▀░┃▘▝▀▘        │   A3 Bridge        │
│ ▸ Gig 11/ │   A┃        │playhead          ░┃B           │ ─────────────────  │
│           │    ◆ m3 "bend"                                │ ◆ m1 Verse  0:08   │
│           ├──────────────────────────────────────────────┤ ◆ m2 Chorus 0:41   │
│           │  ⏮  ◀◀   ( ▶ )   ▶▶  ⏭   ⟲LOOP  ♩COUNT-IN    │ [+Loop] [+Mark]    │
│           │        1:13.42 / 4:51        bar 37.2        │                   │
│           ├──────────────────────────────────────────────┤                   │
│           │ SPEED       PITCH        FINE      TRAINER   │                   │
│           │ ◀ 75 % ▶    ◀ −2 st ▶    ◀ +14¢ ▶  60→100%   │                   │
│           │ ═══●════    ═══●════     ════●═══  +5%/2 loops│                  │
│           │ [50][75][100]            [Tune ref A=440]  ▶ │                   │
├───────────┴──────────────────────────────────────────────┴───────────────────┤
│ PipeWire · 48k · 12 ms · CPU 4% · engine: rubberband-R3                       │
└──────────────────────────────────────────────────────────────────────────────┘
```

### EQ & Mix tab (drawer)

```
┌ EQ & Mix ─────────────────────────────── [Bypass ⏻] [Preset ▾ Bass focus] ┐
│  +12 ┤                                                                    │
│      ┤        ●╮                                                          │
│   0  ┼────────╯ ╰──────●───────────╮      ●──────                          │
│      ┤                             ╰─●──╯                                 │
│  −12 ┤ 31   63   125  250  500  1k   2k   4k   8k   16k                   │
│  Band: [Low shelf][Peak][Peak][Peak][High shelf]  drag dots; wheel = Q     │
│ ── Mix ─────────────────────────────────────────────────────────────────  │
│  Karaoke (center cancel) [○ off]  Width ═●══   Mono [L|L+R|R]  Swap L/R ☐  │
│  Bass isolate ☐  Lowcut ══●═ 80 Hz   Volume ═══●═ −3 dB   Limiter ☑        │
└────────────────────────────────────────────────────────────────────────────┘
```

### Trainer tab

```
┌ Speed Trainer ─────────────────────────────────────────────────────────────┐
│ Loop: A2 Solo ▾        Start [ 60 %]  Target [100 %]  Step [+5 %]           │
│ Step every [2] loops   Mode (•) linear ( ) after N clean passes (manual ✓)  │
│ On target: (•) keep looping ( ) stop ( ) drop back to start                 │
│ Count-in [1 bar ▾]  Gap between loops [0.5 s]   Click track ☐               │
│ Progress  60 ▓▓▓▓▓▓▓░░░░░░░ 100   now 80 %, pass 2/2   [Start ▶] [Reset]    │
└────────────────────────────────────────────────────────────────────────────┘
```

### Settings (modal, sidebar-nav)

```
┌ Settings ──────────────────────────────────────────────────────────────────┐
│ Audio      │ Output device [PipeWire: default ▾]  Buffer [256 ▾]  SR [auto] │
│ Playback   │ Stretch quality (•) best ( ) balanced ( ) low-CPU               │
│ Loops      │ Count-in default [1 bar]  Pre-roll [0 s]  Loop crossfade [10ms] │
│ Keyboard   │ Nudge step [10 ms]  Fine nudge [1 ms]  Snap to zero-cross ☑     │
│ Appearance │ Theme [System ▾]  UI scale [100 %]  Waveform style [filled ▾]   │
│ Library    │ Session files: (•) sidecar .asdx ( ) central DB                 │
│ MIDI/Pedal │ Learn: [Play/Pause ⏺] [Loop ⏺] [Speed− ⏺] [Speed+ ⏺]            │
└────────────────────────────────────────────────────────────────────────────┘
```

## 3. Key interactions

**Loop creation**
- Drag on the detail waveform to create a temporary loop A–B. Looping turns on and play starts at A after the count-in.
- Releasing within 3 px of where the drag started is a click: it seeks only.
- Shift+drag extends the existing loop. Alt+drag pans the waveform.
- Edge handles show a resize cursor and can be dragged. Snap targets, in order: markers, then beat grid if one is detected, then zero-crossings. Hold Ctrl to suppress snapping.
- **Set on the fly:** while the song plays, press `[` for A and `]` for B. You can tap these in time with the music.

**Nudging**
- With A or B selected (click the handle, or `Tab` cycles A → B → whole loop), `←`/`→` move it by the nudge step (10 ms).
- Shift is the coarse step (100 ms). Ctrl is fine (1 ms). With the whole loop selected, the loop moves and keeps its length.
- Every nudge triggers a short "audition" of 0.5 s around the edited point. This makes clean edges easy to find by ear.
- Loop-length helpers: `Ctrl+Shift+←/→` halves or doubles the loop length.

**Count-in / pre-roll**
- *Count-in:* an N-beat metronome click before each loop start. The tempo comes from the loop length divided by the user's beats-per-loop setting, or from detected BPM, and is scaled by the speed setting.
- *Pre-roll:* starts playback X seconds before A so you hear the lead-in. It is drawn as a hatched zone left of A.
- The two can be combined. Both are toggled with `C`. A per-loop override lives in the loop row's context menu.

**Progressive speed trainer**
- Setup: Start %, Target %, Step %, and "every N loops".
- An optional *manual gate* holds the speed until you press `Space+Enter`/a pedal for a "clean pass". This avoids advancing past mistakes.
- The current speed is shown huge in the SPEED dial with a progress ring.
- When the target is reached, a subtle chime plays and one of the chosen end actions runs.
- The trainer state is saved per loop, so you resume where you left off yesterday. "Personal best" speed is stored per loop and shown as a badge in the loop list.

**A/B loop recall**
- Every named loop gets a slot `1`–`9`. The pills in the header bar act as recall buttons.
- Recall jumps to the loop's start and restores the loop's speed, pitch and EQ if "loop owns settings" is on (default: speed only).
- `0` clears the active loop.
- `Ctrl+L` saves the temporary loop as a named loop. The name defaults to the nearest marker, e.g. "Solo".
- There is a loop history stack: `Ctrl+Z` restores the previous loop bounds.

**Markers**
- Press `M` to drop a marker at the playhead; this works while playing. Double-click a marker to rename it.
- `Ctrl+1..9` jumps to markers 1–9. `,` and `.` jump to the previous and next marker.
- Clicking a marker flag in the overview seeks there.
- Shift-click two markers to turn the span between them into a loop.
- `Enter` plays from the last start point: an "again from where I started" button, the most-used practice action.

**Waveform navigation**
- Wheel scrolls. Ctrl+wheel zooms around the cursor. Pinch zoom works on touchpads and touchscreens.
- `Z` zooms to fit the loop. `Shift+Z` zooms to the whole song.
- Auto-follow keeps the playhead at 1/3 of the view width. It suspends while you drag and resumes on play.

**Values:** every dial accepts drag, wheel, arrow keys, double-click (reset to default) and typed entry (click the number).

## 4. Default keyboard map

| Key | Action |
|---|---|
| Space | Play / pause |
| Enter | Play from last start point |
| Shift+Enter | Play from loop A / song start |
| Home / End | Go to start / end |
| ← / → | Seek −/+2 s, or nudge the selected A/B point |
| Shift+← / → | Seek −/+10 s, or coarse nudge |
| Ctrl+← / → | Fine nudge (1 ms) |
| [ / ] | Set loop A / B at the playhead |
| L | Loop on/off |
| Tab | Cycle selection: A → B → whole loop |
| Ctrl+L | Save temp loop as named loop |
| 1–9 / 0 | Recall loop slot / clear loop |
| Ctrl+Shift+← / → | Halve / double loop length |
| C | Count-in / pre-roll toggle |
| T | Trainer start/stop |
| Ctrl+Enter | Trainer: mark clean pass |
| M | Add marker |
| , / . | Previous / next marker |
| Ctrl+1–9 | Jump to marker n |
| − / = | Speed −/+5 % |
| Shift+− / = | Speed −/+1 % |
| Ctrl+0 | Speed 100 % |
| Down / Up | Pitch −/+1 semitone |
| Shift+Down / Up | Pitch −/+5 cents |
| Ctrl+Up | Pitch / fine reset |
| K | Karaoke toggle |
| E | EQ bypass toggle |
| Z / Shift+Z | Zoom to loop / zoom to song |
| Ctrl+wheel, Ctrl+= / Ctrl+− | Zoom in / out |
| F | Follow playhead toggle |
| F11 / Ctrl+Shift+S | Stage mode |
| Ctrl+B | Library sidebar |
| Ctrl+D | Drawer toggle |
| Ctrl+O / Ctrl+S | Open file / save session |
| Ctrl+E | Export (current loop or all, at current speed/pitch) |
| Ctrl+, | Settings |
| Ctrl+Z / Ctrl+Shift+Z | Undo / redo (loop and marker edits) |
| ? | Shortcut cheat-sheet overlay |

All keys can be remapped in Settings › Keyboard. MIDI and USB foot pedals (which often send PageUp/PageDown or arrow keys) are bindable through "Learn". The defaults map PageDown to play/pause and PageUp to "play from last start".

## 5. Visual design principles

1. **Distance-legible.** In Stage mode, the speed %, pitch and time readouts use 32–72 px tabular numerals. The active loop name sits next to them. Glyphs are high-contrast with no thin weights. The target is to be readable from 2–3 m, with the laptop on a music stand.
2. **Big targets.** Primary controls are at least 44 px, or 64 px in Stage mode. Spacing prevents mis-taps when you reach over a guitar neck. ±buttons flank every slider, so you never need a precise drag.
3. **Hands-busy first.** Every frequent action is one key, one pedal or one large tap. Nothing important hides in menus or in hover-only UI.
4. **Dark default, true light mode.**
   - Colors come from tokens (bg, surface, text, muted, accent, loop, marker, warn).
   - Dark mode is a deep neutral grey, not pure black, to reduce halation under stage lights. Light mode is for daylight rooms.
   - The default follows the system setting through the freedesktop portal `color-scheme`.
   - There is a high-contrast variant.
5. **Colour carries meaning, never alone.**
   - The loop region uses an accent tint plus A/B letter flags.
   - Markers are diamonds with labels.
   - When speed ≠ 100 % or pitch ≠ 0, the dial shows a coloured "modified" ring *and* a text badge.
   - The palette is checked for colour-blind safety, avoiding red/green for state.
6. **Calm when playing.** No animation other than the playhead and the trainer progress. Reduced-motion is respected. The waveform does not re-layout during playback.
7. **Original identity.** Rounded "deck" cards, a single warm accent (amber) on neutrals, and a circular speed dial as the signature element. We deliberately avoid ASD's slider-stack look.
8. **Scalable.**
   - UI scale goes from 75 to 200 % and respects HiDPI.
   - The layout is responsive down to 800×480 for Raspberry Pi touchscreens on a music stand.
   - The waveform is rendered at device pixel ratio.
9. **Discoverable.** First launch shows a 3-step coach-mark ("drag to loop", "press [ ] while playing", "try the trainer"). The `?` overlay is always available.
