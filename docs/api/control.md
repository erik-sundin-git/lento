# `lento-control` context pack

Toolkit-free control layer shared by the GUI and the terminal player (ADR 0006, SPEC-INPUT-001).
No egui, crossterm or ratatui here: each frontend converts its keys into `control::Key`.

## Public API

Moved from `apps/cli/src/play/` in M3-03a (no behaviour change):

- `actions`: `Action` (the action set), `PromptKind`/`Prompt` (the one-line prompt), `View`
  (what the player knows between ticks) with `Aux` (bookkeeping and UI modes), `plan(&mut View, Action) -> Plan`
  (`Plan { commands, save, quit }`, pure: no I/O), `commit(&mut View, Prompt) -> Vec<Command>`
  (a finished prompt line), `snap_text`, and `HELP` (`&[(group, &[(key, text)])]`, the key help table).
- `loopkeys`: `Sel` (what the arrows nudge) and the `View` methods for A/B, nudges, halve/double, markers and named loops; by id (for the window): `marker_label`, `rename_marker_id`, `move_marker_id`, `delete_marker_id` (all set `aux.dirty`, as `AddMarker` now does)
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

Planned: `gui_map`, session wiring.

## Invariants and gotchas

- Depends on `engine`, `session` and `types` only (plus `serde_json`); never on a UI toolkit.
- `View` tracks loop, speed and pitch as commanded (optimistic), with `hold_pos`/`hold_loop` so stale engine echoes
  cannot undo a key. Frontends call `note_sent` for every command they send.
- May start the waveform pyramid fill thread (`WaveSource`, later); nothing here runs on an audio thread.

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
- `WaveSource` starts one `wave-fill` thread per song: it follows `Pcm::frames_ready` (10 ms sleeps when caught up) and
  folds ~1 s chunks into the pyramid. A short `fill` (length hint low, e.g. VBR) builds a larger pyramid, catches it up
  and swaps it in (no flat tail). A new song, `set_song(None)` or drop stops and joins it (≤ ~10 ms plus one chunk).
  Nothing here runs on an audio thread.
## PlayheadEstimator

`playhead::PlayheadEstimator` (M3-07, SPEC-PLAY-012, SPEC-GUI-002 AC6): the drawn playhead between engine snapshots. Used by the GUI and the terminal player.

- `new(now)`, `set_offset_ms(i32)` (clamped to -500..=500, positive = sound arrives later, so the line is drawn earlier; applied only while playing), `offset_ms()`.
- `feed(pos_secs, state, speed_ratio, region: Option<(a, b)>, now)`: call on every snapshot (every frame is fine). Pass the loop only while looping is on.
- `wrapped(now)`: on `Event::LoopWrapped`; moves to A at once. `at(&mut now) -> secs`: the position to draw.
- Behaviour: extrapolates at the speed; snaps on a start/stop transition or a snapshot more than 50 ms from the estimate; otherwise corrects 20% per new snapshot (snapshots are up to 10 ms old, unstamped); never moves back while playing (except one step when the offset changes); stops at B; holds when paused or when the position has not changed for 40 ms (gap rest, count-in hold).
- Gotcha: the estimator has no clock; pass any monotonic `Instant`. Tests map a manual stream clock onto `Instant`s.
- `[gui] playhead_offset_ms` comes from `Config::playhead_offset_ms()`. The TUI gets it through `Init::offset_ms` and does not call `wrapped` (a wrap is a jump > 50 ms, so it snaps).

## Session wiring

`control::session` (M3-10a; moved from the CLI's `play/mod.rs` and `sess.rs`; used by both frontends).

- `SessionCtx { target, session, existed, warnings, relink, corrupt }` (`SessionCtx::new`), `Target::{Song{store,song,key}, Key, File}`. `save(&Session) -> Result<(), String>` writes through `Store::save_for` (plus a pending relink or corrupt-file set-aside, and `touch_recent`). Opening (`--session`, `--relink`, config) stays in `apps/cli/src/sess.rs`.
- View side: `apply(ev, &mut View)` (engine echoes into the view, sets `aux.dirty`), `restore(&Engine, &mut View, &Init)` (loop, grid, practice, flags, position, play), `sync(&mut View)` (view -> `Session`), `save(&mut View, Option<&SessionCtx>)`, `autosave_tick(&mut View, &mut Autosave, Option<&SessionCtx>)` (debounce on `view.aux.clock`).
- `Init { path, start, paused, flags, loop_name, offset_ms }`; `restore` sends `Play` unless `paused`.
- GUI helpers (M3-10b): `open_song(&Store, &Path) -> Result<Opened, String>` (`Opened::Ready(ctx)` or `Opened::Relink{yes, no}`; read-only, does file I/O, call off the UI thread), `new_view(session, speed, pitch) -> View`, `param_commands(&mut View) -> Vec<Command>` (speed, pitch, quality of the session; `restore` does not send these).
- `SessionCtx::save` does a pending relink or corrupt-file set-aside on every call: after the first successful save the caller clears `relink` and `corrupt`.
- GUI use (`apps/gui/src/files.rs`, `gui::Files`): Open (rfd), Ctrl+O, drop, a Recent menu and the relink dialog all end in `open_song` on a helper thread, then `Load`; `Loaded` runs `param_commands` and `restore`. Saves (autosave with the `Autosave` debounce, Ctrl+S, song switch, exit) go to a writer thread that owns the `SessionCtx`. `Files` owns the GUI's one `View` (`App` feeds it the estimated playhead and applies gestures to it).

## Mouse loops

`mouse.rs` (M3-06b, SPEC-GUI-010, SPEC-LOOP-001/031): pure `View` methods that return the commands; the frontend calls `note_sent` for each. Times are song seconds, clamped to the song; `free` is Ctrl held (no grid snapping, also off without a grid).

- `click_seek(t)`: `Seek` only, sets `pos`. `drag_loop(p, q, free)`: new loop (any order; a whole number of snap units with a grid), looping on, then `PlayFromA`. `drag_flag(is_a, t, free)`: moves one edge, swaps if crossed. `extend_loop(t, free)`: Shift+drag, moves the edge past which `t` lies, or the nearer one. The last two do nothing without a loop.
- A dragged loop is in `View::a/b/region` like a keyed one, so `[` after it starts a new loop (SPEC-LOOP-001 AC2).

## Saved loops by id

`slots.rs` (M3-15a, SPEC-LOOP-020): `View` methods for the window's slot buttons, which name their loop (the terminal's `W`/`X` act on the active one). Each sets `msg` and `aux.dirty`.

- `default_loop_name()` (`Loop n`), `slot_loop(slot) -> Option<(id, name)>`, `save_loop_named(name)` (empty name: the session default; needs a loop), `overwrite_loop(id)` (A, B, speed and grid flag from the current loop), `rename_loop_id(id, name)`, `delete_loop_id(id)` (the temporary A-B loop stays).
- Recall is still `Action::RecallSlot(n)` through `plan`. The GUI row is `apps/gui/src/slots.rs`; the trainer card is `apps/gui/src/trainer.rs` (toggle = `Action::ToggleTrainer`, settings edit `view.aux.pr.trainer`).

## GUI key map

`gui_keys.rs` (M3-09, SPEC-GUI-020 `[MVP]`, SPEC-INPUT-011). One table, `gui_bindings() -> Vec<Binding{key, to: Bound, group, keys, what}>`, feeds lookup and help.

- `gui_map(Key) -> Option<Action>`: player actions (play, seek, loop, markers, speed/pitch, `Ctrl+L`, `1`-`9`, `0`, `T`, `C`, pedals PgUp/PgDn). `gui_ui(Key) -> Option<UiAction>`: window things that are not `Action`s (`Open`, `Save`, `Settings`, `ZoomLoop`, `ZoomSong`, `ZoomIn`/`ZoomOut` (`Ctrl+=` / `Ctrl+-`, about the playhead), `ToggleFollow`, `Help`).
- `gui_help() -> Vec<(group, Vec<(keys, what)>)>` for the `?` overlay. Letters are lower case; Shift is part of the key (`Shift+-` is -1 point), except for `?`.
- GUI adapter: `apps/gui/src/keys.rs` (egui to `Key`, `Key::Plus` is shifted `=`, AltGr symbols are plain). `Ctrl+,` calls `App::open_settings()` (M3-11). `Aux::nudge_step` (seconds, default 0.01) is the plain-arrow nudge of a selected loop edge; the GUI sets it from the settings (Shift stays 100 ms, Ctrl 1 ms). `View::recall_loop_id(id)` recalls a saved loop by id.
- `B`/`E` are mapped since M4-12 (`Action::Mix`, see "EQ & Mix").
- Focus (`apps/gui/src/keys.rs::take`): only a focused text field blocks shortcuts; a focused button or value field keeps its plain arrows. Taken keys cancel egui's Tab/arrow focus move; Tab also drops focus. `+` is read as Shift+`=` (US layout); on layouts with a separate `+` key it steps ±1, not ±5.

## Window shell and menu

`shell.rs` (M4-14a, SPEC-GUI-001 `[v1]`): `Shell { sidebar, drawer, tab }` (all closed by default; `toggle_sidebar`, `toggle_drawer`, `show_tab(tab)`), `Tab::{Loops, Eq, Trainer, Export}` (`ALL`, `label()`, `name()` = the config value, `from_name`), `placement(width) -> Placement::{Side, BottomSheet}` (`NARROW_BELOW` = 900 logical px). `UiAction::{ToggleSidebar, ToggleDrawer}` are `Ctrl+B` / `Ctrl+D` in the key table. The GUI saves the state to `[gui] sidebar`, `drawer` (`open`/`closed`) and `drawer_tab`.

`menu.rs` (M4-14b): `menus() -> Vec<Menu{title, entries: Vec<Entry::{Item{label, to: Bound}, Separator}>}>` (File, Edit, View, Playback, Help). Entries are `Bound`s of the key table, so a click runs what the key runs (`App::run`). `shortcut(Bound) -> Option<String>` is the key text of the first binding (`Ctrl+O`); `enabled(&View, Bound)` greys entries that need a song (`duration > 0`) or a loop. A new action gets a menu row by adding it to `menus()`; a test checks every entry has a key.

## EQ & Mix (`mix.rs`, M4-12)

`Action::Mix(MixAction)` goes through `plan` (`View::mix_plan`). `MixAction`: `EqBand{band,db}`, `EqStep`, `Preamp`, `PreampStep`, `AutoPreamp` (DSP-012 AC3), `ToggleEq`, `ToggleBypass`, `Preset(i)` (index into `EQ_PRESETS`), `RecallPreset(n)`/`StorePreset(n)` (user slots 1..=10), `SetChannelMode`, `CycleChannelMode`, `Balance`, `BalanceStep`, `ToggleMono`, `ToggleLimiter`, `Volume(db)`, `VolumeStep`, `ResetSong`, `SpeedPreset(pct)`, `PitchToggle`.

- Values live in `View::session` (`eq`, `playback.{volume,balance,channel_mode,bypass}`; saved per song). Limiter, mono processing and the user preset slots are in `view.aux.mix` (`MixState`; limiter on by default). User presets are in memory only: the config file does not write tables yet, so the frontend loads and stores them (`UserPreset{name, bands, preamp_db}`).
- Readers: `view.eq() -> EqSettings`, `channel_mode()`, `balance()`, `volume_db()` (`-inf` muted), `mix_commands()` (everything above as engine commands; `param_commands` appends it on open). Bands, preamp and balance snap to 0.5 dB / whole points; volume is -60 dB (below: mute) to +12 dB.
- Keys (GUI): `B` process bypass, `E` EQ bypass, `K` channel mode next, `Alt+Up/Down` volume +-1 dB, `Alt+Left/Right` balance +-10, `U`/`I` speed 50 %/75 % toggle, `Y` pitch toggle, `Alt+1-9,0` recall user preset 1-10, `Ctrl+Alt+1-9,0` store, `Ctrl+Shift+R` reset song. Terminal: `b`, `e` only.
- Not wired: applying `Recalled.eq` of a loop (loop-owns-settings) on recall.
