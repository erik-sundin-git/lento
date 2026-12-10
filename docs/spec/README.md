# lento functional specification (v0)

This directory is the **clean-room functional specification** of `lento`, a practice player for musicians. Coding agents implement **only** from these files. The research notes explain the background, but the spec text is the contract: where they disagree, the spec wins.

The spec describes **behaviour**: what a user or a test can observe. It does not prescribe internal design, except where a behaviour depends on it (for example the processing order in `dsp.md`).

## Index

| File | Area | ID prefixes |
|---|---|---|
| [playback.md](playback.md) | Loading, transport, speed, pitch, quality modes, volume, balance, channel modes | `SPEC-PLAY` |
| [loops-markers.md](loops-markers.md) | A-B loop, nudge, pre-roll, count-in, gap, loop presets, markers, speed trainer | `SPEC-LOOP`, `SPEC-MARK`, `SPEC-TRAIN` |
| [dsp.md](dsp.md) | EQ, limiter, processing order | `SPEC-DSP` |
| [sessions.md](sessions.md) | Per-song memory, what is stored, recent files | `SPEC-SESS` |
| [export.md](export.md) | Offline render, formats, range/loop export, batch | `SPEC-EXP` |
| [cli.md](cli.md) | The `lento` command line: subcommands, flags, exit codes | `SPEC-CLI` |
| [gui.md](gui.md) | The `lento-gui` window, interactions, default shortcuts | `SPEC-GUI` |
| [input-control.md](input-control.md) | Actions, key remapping, MIDI, foot pedals, media keys, IPC | `SPEC-INPUT` |

## Requirement format

Each requirement is a level-3 heading followed by a statement and acceptance criteria:

```
### SPEC-LOOP-003 [MVP] Short title
Statement of the behaviour.
- AC1: a concrete, testable check.
```

- **IDs** are `SPEC-<AREA>-<NNN>`, three digits, never reused. A removed requirement keeps its ID, marked *withdrawn*.
- **Priority tags:**
  - `[MVP]`: required for release 0.1 (milestones M1–M3 in `PLAN.md`).
  - `[v1]`: required for release 1.0 (milestones M4 and M6), except the hands-free input specs (SPEC-INPUT-010/020/030/040/041/042, CLI `--headless`/`--input-ipc-server`, `[keys]` overrides), which moved to M10, the last milestone (owner, 2026-12-10).
  - `[v2]`: after 1.0. Listed so the design leaves room for it; not to be implemented yet.
- A requirement tagged `[MVP]` may contain an individual criterion tagged `[v1]`; that criterion is deferred.
- **Acceptance criteria** (AC) are written so a test can check them, headless where possible (null audio backend, generated test signals). Criteria marked *(manual)* need a human listener or a real device.
- "MUST", "SHOULD" and "MAY" have their RFC 2119 meaning.
- Text marked *Informative* explains intent and is not a requirement.

Priority follows `PLAN.md` milestones. Where the story list in the research put an item later than the plan does (markers, loop presets and the speed trainer are in M2), the plan wins and the item is `[MVP]` in its basic form.

## Shared conventions

**Source time.** Every position (playhead, loop points, markers) is stored and exchanged as **seconds of the original song** (f64), measured after the decoder has removed the format's encoder delay (`SPEC-PLAY-002`). Source time does not depend on speed, pitch, sample rate or output device. "1:23.450" always means the same musical moment.

**Speed** is a percentage of the original tempo, 20.0%–200.0%, with 0.1% resolution. 100% is the original. The internal ratio is `speed / 100`. At speed `s`, one second of source time lasts `100 / s` seconds of output.

**Pitch** is a whole number of semitones (−12…+12) plus fine cents (−50…+50). The total shift in cents is `100 × semitones + cents`. Pitch and speed are independent.

**Gain** is in dB. "−∞ dB" means silence.

**Time syntax** shared by the CLI, the GUI's text fields and IPC: `83.5` (seconds), `1:23.450` (m:ss.fff), `1:02:03.250` (h:mm:ss.fff), `start`, `end`, `@name` (marker or loop name), `@name+2.0` / `@name-0.5` (offset in seconds), `@3` (marker number, 1-based in time order). A time outside `[0, duration]` is clamped and a warning is reported.

**Display format.** Times are shown as `m:ss.fff` (milliseconds); songs of an hour or more use `h:mm:ss.fff`. Speed is shown with one decimal (`75.0%`), pitch as `−2 st +15 c`.

**Pass and wrap.** A *pass* is one play-through of the loop from A to B. A *wrap* is the moment playback returns from B to A.

**Test tolerances** used throughout unless a requirement says otherwise:
- Positions: ±1 ms in source time.
- Pitch: ±3 cents on a sine test signal.
- Render duration: ±1 ms of the expected length.
- "No click": the loop-seam click detector (high-pass at 8 kHz, then peak) reports no transient more than 6 dB above the local background.
- Comparisons between renders use tolerances, never bit-identity, except where a requirement asks for determinism.

**Settings precedence** (CLI and GUI alike): explicit command-line flag > environment variable > per-song session > config file > built-in default.

**Names.** The CLI binary is `lento`; the GUI binary is `lento-gui`. Files that the program writes use `lento` in their names and paths. The placeholder name is used until the project is renamed before 1.0.

## Clean-room rules for this spec

- The behaviour targets come from public descriptions of the reference product and from our own UX research. No binaries of the reference product were run or inspected.
- All wording, labels, layouts and key choices are our own. Do not add labels, icons, art or help text from the reference product.
- The spec does not name the reference product or its vendor. Use "the reference product" if a comparison is unavoidable.
- Changes to `docs/spec/` need the human's approval (see `CLAUDE.md`).

## Out of scope

Streaming services and DRM-protected files, mobile apps, video display (only the audio track of a video file is used), and any network service except the optional local IPC socket.

Sources: `docs/research/t1-a1-feature-inventory.md`, `docs/research/t1-a3-stories-scope.md`, `docs/research/t4-a1-gui-ux.md`, `docs/research/t4-a2-cli.md`, `docs/research/t2-a3-dsp-chain.md`, `docs/research/t3-a2-architecture.md`, `PLAN.md`, `CLAUDE.md`; RFC 2119 (https://www.rfc-editor.org/rfc/rfc2119).
