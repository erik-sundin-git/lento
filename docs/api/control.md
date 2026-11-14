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

- `wave` (M3-05): `WaveSource` (`new`, `sync(&Engine)` once per frame: follows the engine's song, restarts on a new one,
  stops after `Unload`; `set_song(Option<Pcm>)`; `pcm`, `pyramid() -> Option<Arc<PeakPyramid>>`, `valid_frames` (redraw
  when it changes), `is_filling`, `rebuilds`) and `columns(&mut self, view: Range<f64> /* song secs */, width, out: &mut Vec<(f32, f32)>) -> WaveColumns`:
  `Bars(n)` (`width` (min, max) columns, the first `n` with data) from the pyramid at ≥ 64 frames/px, from raw `Pcm::read`
  (exact) below that; `Samples{first}` below 1 frame/px: `out[k]` is frame `first + k`, one extra frame each side for the polyline.
  Min/max is over all channels. The terminal player's overview uses it (no second decode).

Planned: `gui_map`, `Viewport`, `PlayheadEstimator`, session wiring.

## Invariants and gotchas

- Depends on `engine`, `session` and `types` only (plus `serde_json`); never on a UI toolkit.
- `View` tracks loop, speed and pitch as commanded (optimistic), with `hold_pos`/`hold_loop` so stale engine echoes
  cannot undo a key. Frontends call `note_sent` for every command they send.
- `WaveSource` starts one `wave-fill` thread per song: it follows `Pcm::frames_ready` (10 ms sleeps when caught up) and
  folds ~1 s chunks into the pyramid. A short `fill` (length hint low, e.g. VBR) builds a larger pyramid, catches it up
  and swaps it in (no flat tail). A new song, `set_song(None)` or drop stops and joins it (≤ ~10 ms plus one chunk).
  Nothing here runs on an audio thread.
