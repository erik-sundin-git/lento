# Loops, markers and the speed trainer

All times are source time (see [README.md](README.md)). The *temporary loop* is the single active A-B region. *Named loops* are saved copies of it.

## A-B loop

### SPEC-LOOP-001 [MVP] Set and toggle an A-B loop
- AC1: A and B can be set (a) at the playhead with one key each, also while playing and in time with the music; (b) by dragging on the waveform (`gui.md`); (c) by typing times (any time syntax).
- AC2: setting B before A swaps them so A < B. Setting A after the B of an existing loop starts a new loop: the old loop is cleared and B waits to be set (owner decision 2026-11-14). Setting A after a lone B (no loop yet) swaps them.
- AC3: the minimum loop length is 50 ms. A shorter request is extended at B; if B would pass the song end, A moves instead.
- AC4: the loop toggle turns looping on and off without losing A and B. Setting both points turns looping on.
- AC5: with looping on, playback that reaches B continues at A. Starting play outside the loop plays normally until it enters the loop, then loops.
- AC6: "clear loop" removes A and B.

### SPEC-LOOP-002 [MVP] Seamless wrap
- AC1: the wrap from B to A uses an equal-power crossfade of 10 ms (setting: 5–20 ms). For loops shorter than 4× the crossfade, the crossfade is a quarter of the loop length.
- AC2: the loop-seam click detector reports no click across 100 consecutive wraps of a 2 s loop of a 1 kHz sine whose A and B fall at non-zero phases, at 50%, 100% and 150% speed.
- AC3: the stretcher is not reset at a wrap: speed, pitch and EQ continue without a gap or a re-priming silence.
- AC4: loop length in output is `(B − A) × 100 / speed` ±1 ms per pass at 100% and above (when gap and count-in are off). Below 100% the stretcher itself moves transients by a few ms (ADR 0001), so there the average pass length over all passes is within ±1 ms, and each single pass is within ±1 ms plus the stretcher's own onset jitter measured inside a pass.
- AC5: each wrap emits a "loop wrapped" event carrying the pass number (1-based, counting from loop start).

### SPEC-LOOP-003 [MVP] Nudge loop points
The user selects A, B or the whole loop (cycle with one key) and moves it in steps.
- AC1: steps of 1 ms (fine), 10 ms (normal) and 100 ms (coarse), forward and back. The step sizes are settings.
- AC2: moving the whole loop keeps its length exactly.
- AC3: nudges keep A ≥ 0, B ≤ duration and B − A ≥ 50 ms; a nudge that would break this stops at the limit.
- AC4: during playback a nudge applies from the next pass; a nudged B that is now behind the playhead wraps at once.
- AC5: [v1] after each nudge, the program plays a 0.5 s audition around the moved point (setting, default on in the GUI).

### SPEC-LOOP-004 [v1] Loop editing helpers
- AC1: halve and double the loop length (B moves; doubling stops at the song end).
- AC2: shift the loop forward or back by its own length.
- AC3: undo and redo restore earlier A/B values (at least 50 steps per song, not saved across sessions).
- AC4: "reset to start/end": A to 0 or B to the song end.

## Pre-roll, count-in, gap

### SPEC-LOOP-010 [MVP] Pre-roll
Pre-roll starts playback a set time before A so the player hears the lead-in.
- AC1: range 0–10 s in 0.1 s steps, default 0. Limited by the song start.
- AC2: pre-roll applies when playback starts at the loop (play from A, loop recall, trainer start). With "pre-roll every pass" on, each wrap goes to `A − pre-roll` instead of A.
- AC3: the pre-roll region is shown before A in the waveform and does not count as part of the loop for pass counting.

### SPEC-LOOP-011 [MVP] Gap between passes
- AC1: a gap of 0–10 s (0.1 s steps) of silence is inserted after B before the next pass. [v1] A "gap equals loop length" option.
- AC2: the output pass before the gap fades out over the crossfade time; the next pass fades in; no clicks.
- AC3: a gap in seconds is in output (wall-clock) time, not scaled by speed. A gap in beats follows the tempo grid (`SPEC-LOOP-032`).

### SPEC-LOOP-012 [MVP] Count-in
Clicks before the loop so the player can come in on time.
- AC1: 0–8 beats, default 4 when on. Beat 1 is accented (higher pitch).
- AC2: with a tempo grid (`SPEC-LOOP-030`), beat length = `60 / (BPM × speed / 100)` seconds. Without one, tempo comes from "beats per loop": beat length = `(B − A) / beats_per_loop × 100 / speed` seconds. [v2] The grid may come from beat detection.
- AC3: count-in plays when playback starts at the loop. With "count-in every pass" it plays before each pass, inside the gap; a gap shorter than the count-in is lengthened to fit.
- AC4: the clicks are generated tones, not affected by EQ or pitch, and go through volume and the limiter.
- AC5: the last click's onset falls exactly one beat before the first sample of A (±2 ms).

### SPEC-LOOP-013 [v1] Start delay and loop count
- AC1: a start delay of 0–30 s of silence before playback begins (for walking to the instrument).
- AC2: loop count: loop forever (default) or N passes (1–999), then stop at B.

## Tempo grid and beat-timed loops

The *tempo grid* gives a song a steady beat so that loops, gaps and pre-roll stay in time with the music. In M2 the user sets it by hand; [v2] beat detection fills the same grid (`SPEC-MARK-003`). The grid assumes a constant tempo; [v2] a detected beat map may vary.

### SPEC-LOOP-030 [MVP] Manual tempo grid
- AC1: the grid is a source tempo in BPM (20.00–300.00, 0.01 resolution, the tempo at 100% speed), a downbeat time (source time of a bar's first beat) and beats per bar (1–16, default 4). Beat *k* lies at `downbeat + k × 60 / BPM` source seconds, for any integer *k*.
- AC2: the BPM can be typed or tapped. Tapping takes at least 4 taps during playback; the BPM is the median tap interval converted to source tempo (`tapped BPM × 100 / speed`). A pause of more than 2 s starts a new tap series.
- AC3: "set downbeat" places the downbeat at the playhead (or a typed time). Nudging the downbeat uses the `SPEC-LOOP-003` steps. Halve and double the BPM are one action each.
- AC4: the grid is stored in the session (`SPEC-SESS-010`) and can be cleared. With no grid, everything in this section is off and loops behave as in `SPEC-LOOP-001`.
- AC5: changing speed or pitch never changes the grid (it is in source time).

### SPEC-LOOP-031 [MVP] Beat-timed loops
- AC1: with a grid set and snapping on (default on when a grid exists), setting A or B at the playhead, by drag, or by marker snaps it to the nearest grid line. The snap unit is beat (default) or bar. Typed times are not snapped. Snapping can be turned off.
- AC2: a snapped loop is a whole number of snap units long (at least one beat). A loop length can also be set directly: "loop N beats/bars from A" (N = 1–64).
- AC3: nudging a snapped A, B or whole loop moves by one snap unit; the `SPEC-LOOP-003` ms steps stay available with snapping off.
- AC4: in time across the wrap: on a click track at the grid tempo with a beat-timed loop, the interval between the last click before B and the first click after A in the output is one beat (`60 / (BPM × speed / 100)` s) ±2 ms, over 100 wraps at 100% and 150% speed, with and without the trainer changing speed at the wrap. Below 100% (tested at 50%) the error of the interval across the wrap is at most the largest beat-interval error measured inside a pass (the stretcher's own jitter) plus 2 ms: the loop adds no more than 2 ms. _(Changed 2026-11-12 with the owner's approval: R3 places clicks up to ±4 ms off at 50% with no wrap involved.)_
- AC5: named loops (`SPEC-LOOP-020`) store whether they were beat-timed; a recalled beat-timed loop keeps its exact A and B even if the grid changes later.

### SPEC-LOOP-032 [MVP] Gap, pre-roll and count-in in beats
- AC1: with a grid set, the gap (`SPEC-LOOP-011`) and pre-roll (`SPEC-LOOP-010`) can be given in beats or bars (0–16 bars) instead of seconds. A gap in beats lasts `n × 60 / (BPM × speed / 100)` s of output, so the next pass starts on the beat.
- AC2: the count-in (`SPEC-LOOP-012`) takes its beat length from the grid when one is set, else from "beats per loop". A count-in in a beat-timed gap fills the last beats of the gap.
- AC3: AC4 of `SPEC-LOOP-031` holds with a gap or pre-roll in beats: the first beat after the gap or pre-roll is one gap length (or one beat) after the last beat before it, ±2 ms.

## Named loops (loop presets)

### SPEC-LOOP-020 [MVP] Save and recall named loops
- AC1: "save loop" stores the current A, B and a name (default: the nearest marker at or before A, else "Loop N"). Named loops per song are unlimited.
- AC2: named loops 1–9 get slots (by creation order, re-assignable [v1]); one key recalls each slot, and "0" clears the active loop.
- AC3: recall sets A and B, makes the loop active, turns looping on, moves the playhead to A (with pre-roll/count-in) and restores the loop's stored speed.
- AC4: a named loop also stores the speed in effect when saved. [v1] With "loop owns settings" on, it also stores and restores pitch and EQ.
- AC5: rename and delete named loops. Editing A/B of a recalled loop changes the temporary loop only, until saved again ("update loop").
- AC6: next/previous named loop (in time order) is available as an action.
- AC7: [v1] export and import a song's named loops and markers as a JSON file (format in `docs/research/t3-a2-architecture.md` §3), to share loop packs.

## Markers

### SPEC-MARK-001 [MVP] Add, rename, delete markers
- AC1: one key adds a marker at the playhead, also during playback; its default label is "Marker N".
- AC2: markers are unlimited, kept sorted by time, and each has a label and an optional colour.
- AC3: rename, move (type a time or drag in the GUI) and delete markers. Two markers within 1 ms are allowed.

### SPEC-MARK-002 [MVP] Navigate markers
- AC1: jump to the previous or next marker relative to the playhead. "Previous" within 0.5 s after a marker goes to the one before it.
- AC2: jump to marker 1–9 (time order).
- AC3: [v1] make a loop from marker i to marker i+1, or between any two chosen markers.

### SPEC-MARK-003 [v2] Bar and beat markers
Detect beats and downbeats and fill the tempo grid (`SPEC-LOOP-030`) from them; the user can correct it with the manual controls. Generate markers every N bars from the grid.

## Speed trainer

### SPEC-TRAIN-001 [MVP] Automatic speed ramp
The trainer changes speed step by step while the loop repeats.
- AC1: settings: start speed, target speed, step (0.1–50 percentage points) and "every N passes" (1–99). Defaults: 60%, 100%, 5, 2.
- AC2: starting the trainer sets the speed to the start value, turns looping on and plays from A.
- AC3: after every N completed passes, speed moves one step towards the target and never overshoots it. The new speed starts exactly at the wrap.
- AC4: a start above the target ramps down.
- AC5: when the target is reached, the default action is "keep looping at the target". [v1] Other actions: stop, or drop back to the start speed and ramp again.
- AC6: the current speed, pass count within the step (e.g. "pass 1/2") and progress from start to target are reported to the frontends.
- AC7: changing speed by hand during a run stops the trainer and keeps the current speed.
- AC8: worked example: start 60, target 70, step 5, N 2 → passes 1–2 at 60%, 3–4 at 65%, 5 onward at 70%.

### SPEC-TRAIN-002 [v1] Trainer extras
- AC1: *manual gate*: speed only steps up after the user confirms a clean pass (key or pedal) during or at the end of the pass.
- AC2: trainer settings and the reached speed are saved per named loop; restarting resumes from the saved speed (option).
- AC3: the highest speed reached for each named loop ("personal best") is stored and shown in the loop list.
- AC4: a soft chime marks reaching the target (setting, default on).
- AC5: [v2] the same ramp applied to pitch.

Sources: `docs/research/t1-a1-feature-inventory.md` (§3), `docs/research/t1-a3-stories-scope.md` (S3, S4, S9–S11, S16), `docs/research/t4-a1-gui-ux.md` (§3), `docs/research/t2-a1-timestretch.md` (looping), `PLAN.md` (§2 Looping, M2), `CLAUDE.md` (rule 4).
