# `slowdown-control` context pack

Toolkit-free control layer shared by the GUI and the terminal player (ADR 0006, SPEC-INPUT-001).
No egui, crossterm or ratatui here: each frontend converts its keys into `control::Key`.

## Public API

Empty stub (M3-01). Planned contents, added by M3-03/05/06a/07/10:
`Action`, `View`, `Plan`/`plan()` → engine commands, the loop-key rules, `HELP`, `Key` with
`tui_map`/`gui_map`, `WaveSource`, `Viewport`, `PlayheadEstimator`, session ↔ engine restore and autosave.

## Invariants and gotchas

- Depends on `engine`, `session`, `config` and `types` only; never on a UI toolkit.
- May start the waveform pyramid fill thread (`WaveSource`); nothing here runs on an audio thread.
