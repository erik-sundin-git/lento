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

## Viewport

`control::Viewport` (`viewport.rs`): the detail waveform window, pure maths. Times are seconds of the song; x is in points from the left edge.

```rust
Viewport::new(duration, width_px) // whole song, follow on
v.start() / v.span() / v.end() / v.secs_per_px() / v.time_at(x) / v.x_at(t)
v.zoom_at(x, factor)       // factor < 1 zooms in; time under x stays fixed (except when clamped at the song edges)
v.pan_px(dx)               // clamped to the song
v.zoom_to_song() / v.zoom_to_loop(a, b) / v.set_width(px) / v.set_duration(s)
v.toggle_follow() / set_follow(on) / pause_follow() / on_play() / follow_active()
v.follow_playhead(t)       // keeps t at 1/3 of the width when follow is active
```

- Zoom range: whole song down to `MIN_SECS_PER_PX` = 1 ms per pixel.
- Dragging or scrolling calls `pause_follow()`; `on_play()` resumes it. `set_follow` clears the pause.
