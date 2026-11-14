# `slowdown-control` context pack

Toolkit-free control layer shared by the GUI and the terminal player (ADR 0006, SPEC-INPUT-001).
No egui, crossterm or ratatui here: each frontend converts its keys into `control::Key`.

## Public API

Moved from `apps/cli/src/play/` in M3-03a (no behaviour change):

- `actions`: `Action` (the action set), `PromptKind`/`Prompt` (the one-line prompt), `View`
  (what the player knows between ticks) with `Aux` (bookkeeping and UI modes), `plan(&mut View, Action) -> Plan`
  (`Plan { commands, save, quit }`, pure: no I/O), `commit(&mut View, Prompt) -> Vec<Command>`
  (a finished prompt line), `snap_text`, and `HELP` (`&[(group, &[(key, text)])]`, the key help table).
- `loopkeys`: `Sel` (what the arrows nudge) and the `View` methods for A/B, nudges, halve/double, markers and named loops
  (`save_loop_key`, `recall_slot_key`, `step_loop_key`, `recall_named`, `rename_loop_key`, `delete_loop_key`).
- `train`: `Pr` (trainer settings and progress, count-in, pre-roll, gap), `Gap`, `Flags` (incl. `--trainer*`), `trainer_text`/`trainer_prompt`, `check_span`, and the `View` practice methods.
- `practice`: `Grid`, `Ctx` (a `TimeContext` over the session's markers), `parse_span`, `unit_name`, `marker_before`.
  Errors are plain `String` messages; the CLI wraps them in its usage error.
- `fmt_time(secs)`: `m:ss.t`.

- `key` (M3-03b): `Key { code: Code, mods: Mods }` (toolkit-free; `Code::Other` for unnamed keys), `tui_map(Key) -> Option<Action>`
  (the terminal map; saved loops: `S`/Ctrl+L, `1`-`9`, `;` `'` prev/next, `W`/`X` rename/delete; `T`/`t` trainer; incl. AltGr and Alt+digit rules) and `prompt_key(&mut View, Key) -> Vec<Command>` (prompt line editor).
  The CLI converts crossterm events in `apps/cli/src/play/keys.rs`.

Planned: `gui_map`, `WaveSource`, `Viewport`, `PlayheadEstimator`, session wiring.

## Invariants and gotchas

- Depends on `engine`, `session` and `types` only (plus `serde_json`); never on a UI toolkit.
- `View` tracks loop, speed and pitch as commanded (optimistic), with `hold_pos`/`hold_loop` so stale engine echoes
  cannot undo a key. Frontends call `note_sent` for every command they send.
- May start the waveform pyramid fill thread (`WaveSource`, later); nothing here runs on an audio thread.

## PlayheadEstimator

`playhead::PlayheadEstimator` (M3-07, SPEC-PLAY-012, SPEC-GUI-002 AC6): the drawn playhead between engine snapshots. Used by the GUI and the terminal player.

- `new(now)`, `set_offset_ms(i32)` (clamped to -500..=500, positive = sound arrives later, so the line is drawn earlier; applied only while playing), `offset_ms()`.
- `feed(pos_secs, state, speed_ratio, region: Option<(a, b)>, now)`: call on every snapshot (every frame is fine). Pass the loop only while looping is on.
- `wrapped(now)`: on `Event::LoopWrapped`; moves to A at once. `at(&mut now) -> secs`: the position to draw.
- Behaviour: extrapolates at the speed; snaps on a start/stop transition or a snapshot more than 50 ms from the estimate; otherwise corrects 20% per new snapshot (snapshots are up to 10 ms old, unstamped); never moves back while playing (except one step when the offset changes); stops at B; holds when paused or when the position has not changed for 40 ms (gap rest, count-in hold).
- Gotcha: the estimator has no clock; pass any monotonic `Instant`. Tests map a manual stream clock onto `Instant`s.
- `[gui] playhead_offset_ms` comes from `Config::playhead_offset_ms()`. The TUI gets it through `Init::offset_ms` and does not call `wrapped` (a wrap is a jump > 50 ms, so it snaps).
