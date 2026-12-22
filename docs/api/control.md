# `lento-control` context pack

Toolkit-free control layer shared by the GUI and the terminal player (ADR 0006, SPEC-INPUT-001).
No egui, crossterm or ratatui here: each frontend converts its keys into `control::Key`.

## Summary
Toolkit-free control layer shared by the GUI and the terminal player (ADR 0006): actions, view state, key maps and pure frontend logic. No egui, crossterm or ratatui here.
- `Action`, `View`, `plan(&mut View, Action) -> Plan { commands, save, quit }`: pure; the frontend sends the `commands` to the engine and calls `note_sent` for each.
- `Key { code, mods }`, `tui_map`, `gui_map`, `prompt_key`: each frontend converts its own key events to `Key`.
- `session` module: `SessionCtx`, `open_song`, `restore`, `sync`, `save` wire a song's session to a `View`.
- `WaveSource` + `columns(view, width, out)`: waveform columns from the pyramid or raw PCM; runs one `wave-fill` thread per song.
- `Viewport`: pure zoom/pan/follow maths for the detail waveform (song seconds, x in points).
- `PlayheadEstimator`: drawn playhead between engine snapshots (needs a monotonic `Instant`).
- Also: mouse loop methods, saved loops by id, EQ and mix readers, loop drawer rows, undo, trainer panel logic (`Opts`, `start`, `confirm`).
- `View` tracks loop, speed and pitch optimistically (`hold_pos`/`hold_loop` stop stale engine echoes), so always call `note_sent`.
- Times are seconds of the original song. Errors are plain `String` messages.
- Nothing here runs on an audio thread; the only thread it starts is the `wave-fill` thread.
- Session saves and `open_song` do file I/O: call them off the UI thread.
- `i18n` (M6-07a, ADR 0010): `I18n::new(locale)`, `tr(id)`, `tr_args(id, &[(name, value)])` over embedded Fluent files `crates/control/i18n/{en,sv}/lento.ftl` (missing id falls back to en, unknown id returns itself); `resolve_locale(config, LC_ALL, LC_MESSAGES, LANG)` is pure, `resolve_locale_env` reads the environment; config `[gui] language` (`auto` default). Tests keep en and sv ids and placeholders in step and check every `tr("..")` id in `crates/control/src` and `apps/`.
- `i18n::set_current(Arc<I18n>)` (M6-07d): the frontends call it next to their own `set`; control builds `View::msg`, `trainer_text`, `practice_text`, mixer and mix status text through its crate-private `tr!` in that locale (English when unset; `with_scoped` overrides per thread in tests). `Sel::name()` and `mix::mode_label` return `String`. Errors from lower crates (`Result<_, String>`) stay English.
- `stems` module (M5-08a, builtin wired M5-08c): the only frontend route to `lento-stems`: `Backend::{Builtin, Demucs, AudioSeparator, Fake(n)}`, `Backend::cache_model` (prefixed per backend, path-safe), `open(cache, fast_id, backend, pcm) -> Opened::{Cached(SongStems), Splitting(Split)}`, `start` (forced re-split), `cached`, `default_cache`, `Split::{progress, is_finished, cancel, model, finish}`, `SongStems::{names, len, is_empty, rate_channels, tracks}`, `stem_tracks` (the single hand-off to `StemTracks`), `ModelDownload::start -> Result` (dropping it cancels), `open_in`/`start_in` (same, with an explicit `Models` dir), `candidates()` and `find_cached(cache, fast_id, backends, model)` (cache look-up shared by CLI and GUI), `model_path`, `error_text`; nested stems (M7-03, ADR 0011): `cached` (and so `open`/`find_cached`) returns the split with its cached second passes as `<parent>/<child>`, `start_nested(cache, fast_id, song_backend, &song, parent, child_backend, models)` runs a second pass on one stem (cached under the parent stem + child model; `finish` returns the song with the children nested), `stem_tracks` names the tracks so the engine and export apply the nested mix rule, `Backend::FakeNested(n)` is the test child backend; M7-04: `Backend::LeadBacking(model)` (cache dir `external-lead-backing-<model>`), `lead_backing_profiles() -> Vec<ProfileInfo { backend, model, label, hint }>` (the RoFormer default carries the hint "GPU recommended; about 12 min per audio-minute on CPU", keys `stems-profile-lead-backing*`), `has_second_pass`, `start_nested` rejects an already nested parent (`vocals/lead`) and a second pass whose parent split was stored again meanwhile is not cached (warning from `finish`); re-exports `Cache` (= `StemCache`), `Models` (= `ModelStore`), `MODELS`, `ModelInfo`, `DEFAULT_MODEL_ID`. Progress ≥ 1/s is tested in lento-stems' job tests. Errors are user-facing `String`s; no stem count is assumed.
- `analysis` module (M7-07, decision D4): `open(cache: Option<&Path>, fast_id, pcm) -> Opened::{Cached(Box<Analysis>), Running(Job)}` (thread `analysis`; `Job::{progress, is_finished, cancel, finish}`, dropping a `Job` cancels), `cached(root, fast_id)`, `default_cache()` (`$XDG_CACHE_HOME/lento/analysis`; file `<fast_id>/algo-<ALGO_VERSION>.json`, other versions ignored), `grid_of`, `key_of(&Analysis) -> Option<(tonic 0..11, minor)>` (Q10: the key label), `View::apply_analysis(&Analysis) -> Option<Command>` (fills the grid only when none or an auto one; the frontend calls `open` after the song loads and applies the result when finished; the terminal player is wired (M7-07b: after `Decoded`, polled in its loop, dropped with the run); the GUI is not yet).
- `mixer` module (M5-08d): the stem mixer for terminal and GUI. `Mixer` (names, `sel`, `active`; the levels live in `Session::stems`), `StemAction::{ToggleMode, Next, Prev, Gain(dB), Mute, Solo, Reset, Preset(n)}` (`Action::Stem`), `Mixer::apply(&mut StemMix, a) -> (Vec<Command>, msg)`, `rows` (`Row` = name, gain text (`off` at -60), mute, solo, selected), `levels`/`level` (-60 dB is sent as `-inf`), `presets` (session built-ins for the loaded names, then the user's), `View::stem_plan`, `View::stems_loaded(names, model)`, `session::load_stems(engine, view, tracks, names, model)` (the one route to load stems: `restore` and the GUI split use it). `Aux::stems` is the mixer, `Aux::stems_offer` (cached `SongStems` + model) is loaded into the engine by `session::restore` (terminal player only; the GUI looks up and builds cached stems on a worker and loads them with `session::load_stems`). Keys: `f` toggles mixer mode (`key::tui_map`); while on, `key::tui_map_in(view, key)` maps arrows, `m`, `s`, `0`, `1`-`9`, Esc (`mixer_map`).
- Depends on: `analysis`, `engine`, `session`, `stems`, `types` (plus `serde_json`). Used by: CLI (terminal player), GUI.

## Public API

Moved from `apps/cli/src/play/` in M3-03a (no behaviour change):

- `actions`: `Action` (the action set), `PromptKind`/`Prompt` (the one-line prompt), `View`
  (what the player knows between ticks) with `Aux` (bookkeeping and UI modes), `plan(&mut View, Action) -> Plan`
  (`Plan { commands, save, quit }`, pure: no I/O), `commit(&mut View, Prompt) -> Vec<Command>`
  (a finished prompt line), `snap_text`, and `HELP` (`&[(group_id, &[(key, text_id)])]`, the key help table; `tui-group-…` and `tui-help-…` Fluent ids, shown through `tr`).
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
- `send_counted(&Engine, &mut View, Command)`: sends and adds 1 to `aux.pending_params` when the engine echoes `ParamsChanged` for it. `restore` sends its params commands this way and the GUI sends `param_commands` this way: an uncounted echo would use up a key press's count, and its stale speed would undo that key.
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

`gui_keys.rs` (M3-09, SPEC-GUI-020 `[MVP]`, SPEC-INPUT-011). One table, `gui_bindings() -> Vec<Binding{key, to: Bound, group, keys, what}>`, feeds lookup and help; `group` and `what` are Fluent ids (`keys-group-…`, `keys-…`), empty `what` hides the row.

- `gui_map(Key) -> Option<Action>`: player actions (play, seek, loop, markers, speed/pitch, `Ctrl+L`, `1`-`9`, `0`, `T`, `C`, pedals PgUp/PgDn). `gui_ui(Key) -> Option<UiAction>`: window things that are not `Action`s (`Open`, `Save`, `Settings`, `ZoomLoop`, `ZoomSong`, `ZoomIn`/`ZoomOut` (`Ctrl+=` / `Ctrl+-`, about the playhead), `ToggleFollow`, `Help`).
- `gui_help() -> Vec<(group_id, Vec<(keys, what_id)>)>` (the GUI translates the ids) for the `?` overlay. Letters are lower case; Shift is part of the key (`Shift+-` is -1 point), except for `?`.
- GUI adapter: `apps/gui/src/keys.rs` (egui to `Key`, `Key::Plus` is shifted `=`, AltGr symbols are plain). `Ctrl+,` calls `App::open_settings()` (M3-11). `Aux::nudge_step` (seconds, default 0.01) is the plain-arrow nudge of a selected loop edge; the GUI sets it from the settings (Shift stays 100 ms, Ctrl 1 ms). `View::recall_loop_id(id)` recalls a saved loop by id.
- `B`/`E` are mapped since M4-12 (`Action::Mix`, see "EQ & Mix").
- Focus (`apps/gui/src/keys.rs::take`): only a focused text field blocks shortcuts; a focused button or value field keeps its plain arrows. Taken keys cancel egui's Tab/arrow focus move; Tab also drops focus. `+` is read as Shift+`=` (US layout); on layouts with a separate `+` key it steps ±1, not ±5.

## Window shell and menu

`shell.rs` (M4-14a, SPEC-GUI-001 `[v1]`): `Shell { sidebar, drawer, tab, trainer_strip }` (sidebar and drawer closed, trainer strip shown by default; `toggle_sidebar`, `toggle_drawer`, `toggle_trainer_strip`, `show_tab(tab)`), `Tab::{Loops, Eq, Trainer, Export}` (`ALL`, `label()`, `name()` = the config value, `from_name`), `placement(width) -> Placement::{Side, BottomSheet}` (`NARROW_BELOW` = 900 logical px). `UiAction::{ToggleSidebar, ToggleDrawer, ToggleTrainerStrip}` are `Ctrl+B` / `Ctrl+D` / `Ctrl+T` in the key table (View menu: Library sidebar, Drawer, Trainer strip; M4-30). The GUI saves the state to `[gui] sidebar`, `drawer` (`open`/`closed`), `drawer_tab` and `trainer_strip` (`shown`/`hidden`; unset = shown).

`menu.rs` (M4-14b): `menus() -> Vec<Menu{title, title_id (Fluent id), entries: Vec<Entry::{Item{label, id (Fluent id `menu-item-…`), to: Bound}, Separator}>}>` (File, Edit, View, Playback, Help). Entries are `Bound`s of the key table, so a click runs what the key runs (`App::run`). `shortcut(Bound) -> Option<String>` is the key text of the first binding (`Ctrl+O`); `enabled(&View, Bound)` greys entries that need a song (`duration > 0`) or a loop. A new action gets a menu row by adding it to `menus()`; a test checks every entry has a key.

## EQ & Mix (`mix.rs`, M4-12)

`Action::Mix(MixAction)` goes through `plan` (`View::mix_plan`). `MixAction`: `EqBand{band,db}`, `EqStep`, `Preamp`, `PreampStep`, `AutoPreamp` (DSP-012 AC3), `ToggleEq`, `ToggleBypass`, `Preset(i)` (index into `EQ_PRESETS`), `RecallPreset(n)`/`StorePreset(n)` (user slots 1..=10), `SetChannelMode`, `CycleChannelMode`, `Balance`, `BalanceStep`, `ToggleMono`, `ToggleLimiter`, `Volume(db)`, `VolumeStep`, `ResetSong`, `SpeedPreset(pct)`, `PitchToggle`.

- Values live in `View::session` (`eq`, `playback.{volume,balance,channel_mode,bypass}`; saved per song). Limiter, mono processing and the user preset slots are in `view.aux.mix` (`MixState`; limiter on by default). User presets (`UserPreset{name, bands, preamp_db}`) are kept in the config as `[eq.presets.N]` (`docs/api/config.md`): the frontend loads them into `mix.presets` at startup and, after each `StorePreset`, saves what `mix.take_stored() -> Vec<(slot, UserPreset)>` returns (each slot once).
- Readers: `view.eq() -> EqSettings`, `channel_mode()`, `balance()`, `volume_db()` (`-inf` muted), `mix_commands()` (everything above as engine commands; `param_commands` appends it on open). Bands, preamp and balance snap to 0.5 dB / whole points; volume is -60 dB (below: mute) to +12 dB.
- Keys (GUI): `B` process bypass, `E` EQ bypass, `K` channel mode next, `Alt+Up/Down` volume +-1 dB, `Alt+Left/Right` balance +-10, `U`/`I` speed 50 %/75 % toggle, `Y` pitch toggle, `Alt+1-9,0` recall user preset 1-10, `Ctrl+Alt+1-9,0` store, `Ctrl+Shift+R` reset song. Terminal keys: see "Terminal effect keys" below.
- Not wired: applying `Recalled.eq` of a loop (loop-owns-settings) on recall.

## Loops & Markers drawer (M4-16a)

`drawer.rs` (SPEC-GUI-013 AC4, MARK-002 AC3, GUI-010 AC6, LOOP-020 AC7): pure `View` methods, each marks `aux.dirty`.
- `loop_rows() -> Vec<LoopRow{id, name, a, b, slot, active, reached, best}>` (time order; `reached`/`best` are speed ratios from `Loop.trainer_reached`/`personal_best`), `marker_rows() -> Vec<MarkerRow{id, number, label, t}>`, `percent_text(ratio)`.
- `set_loop_times(id, a, b)` / `set_loop_text(id, a, b)` (typed `1:23.5`, `@3`, marker names; a bad text keeps both, message in `msg`): ordered and clamped like any loop; the active loop's live region follows (returns `SetLoop`). `parse_time(text)`.
- `loop_between_markers(id1, id2)` (either order, plays from A), `loop_from_marker(id)` (to the next marker; none after the last).
- `export_loops_file(path)` / `import_loops_file(path) -> Result<(loops, markers)>` over `Session::export_loops_json`/`import_loops_json`.

## Loop helpers and undo (M4-16b)

`loop_edit.rs` (SPEC-LOOP-004 AC1/AC2/AC4, LOOP-003 AC5, GUI-010 AC5): `View::shift_loop(forward)` (by its own length; the song's ends stop it, the length stays), `reset_loop_start()` (A to 0), `reset_loop_end()` (B to the song end); halve/double are `scale_loop(0.5/2.0)` (`Action::HalveLoop`/`DoubleLoop`).
- `snap_edge(t, tol_secs, window: Option<(&[f32] mono, t0, rate)>)`: nearest marker within `tol`, else the nearest zero crossing, else `t`; `grid_snaps()` (a tempo grid snaps instead). The GUI calls it for un-Ctrl'd drags with `tol` = 8 px.
- `Audition { enabled (default true), start(view, point), tick(view) }`: after a nudge seek 0.25 s before the point and play, 0.5 s later pause and seek back (`aux.clock`). Nothing while playing or with no song. `moved_point(before, after)` names the nudged edge.
- `undo::Undo`: `observe(&View, song)` once per frame turns any loop change into a step (up to `DEPTH` = 50, cleared on a new song number); `undo(&mut View)`/`redo` return the commands; `can_undo`/`can_redo`. `Ctrl+Z` / `Ctrl+Shift+Z` are `UiAction::{Undo, Redo}` (also in the Edit menu). Every loop change counts, including a recall, a trainer region change and a typed edit, so these use up the 50 steps too.

## Trainer panel logic (M4-17)

`trainer_ui.rs` (SPEC-TRAIN-001 AC5, TRAIN-002 AC1-AC4; exported as `TrainerDriver`, `AtTarget`): `Driver` sits beside `View` (the GUI's `App` owns one).
- `Opts { at_target: AtTarget::{Keep, Stop, Again}, gate, resume, chime (default on) }`, stored per song in `Session.trainer.extra` (`Opts::load/store`; keys `at_target`, `gate`, `resume`, `chime`). `driver.opts` is public; call `opts.store(&mut view.session)` after a change.
- `start(view)` (needs a loop; `StartTrainer`, or with the gate `SetSpeed(start)` + `PlayFromA`; `resume` starts at the active loop's `trainer_reached` when it lies inside the ramp; the settings are also written to the loop's `trainer`), `stop()`, `toggle(view)`, `reset(view)` (stop, speed back to start), `running(view)`, `gate_speed()`, `confirmed()`.
- `confirm(view)` (`Ctrl+Enter`, `UiAction::TrainerConfirm`): marks the current pass clean. `on_wrap(view)` on each `Event::LoopWrapped`: with the gate, a confirmed pass counts; after `every` clean passes the speed steps toward the target (the step is sent when the wrap is heard, so it lands a few ms after the wrap, unlike the engine ramp). A speed change by hand ends a gate run.
- `observe(view)` once per frame: loads `Opts` when the song changes, records `trainer_reached` and `personal_best` (ratios) on the active saved loop while a ramp runs (marks the session dirty), and when the target is reached once: counts a chime and runs the `AtTarget` action (`Stop` = `StopTrainer`, `Again` = `StartTrainer` again). `take_chime()` is true once per target reached.
- `chime_samples(rate)`: a generated 0.25 s, 880 Hz sine burst with fades. `chime()` is the `Command::PlayCue` that plays it once (at `CHIME_RATE` 48 kHz; the engine converts the rate): both frontends send one per `take_chime()` (the GUI in `loop_edits`, the terminal player in `run_loop`, which also runs `observe` every tick). The setting is checked by `take_chime`, so no cue is sent with it off.
- The practice row's `T` key and toggle go through the driver, not `Action::ToggleTrainer`'s planner path (the GUI intercepts it).

## Export (M4-18)

`export.rs` holds only the Export tab's plain state (SPEC-GUI-014 Export): `ExportOpts` (`Default` = WAV 16, whole song, template `{stem}-{speed}.{ext}`, next to the song), `ExportFmt` (`ALL`, `label()`), `ExportScope`. `control` has no render or decode dependency (ADR 0006; render is a dev-dependency for `tests/export_playback.rs` only). The runner (`Request`, `Running`, `Update`, `batch`) is `lento_render::background`; turning options and the view into render `Settings`, names and the title preview is `apps/gui/src/export_settings.rs` (`OptsExt::{format, settings, file_name, target}`, `title_preview`).
- GUI: `apps/gui/src/export_panel.rs` (format buttons, MP3 only with the gui `mp3` feature, quality, scope, fades, normalise, name template, folder typed as text, previews, Start/Cancel with a progress bar ("Decoding..." first), inline "Replace it?" prompt, and the playlist batch run). `Ctrl+E` (`UiAction::Export`, also File > Export...) toggles the tab. The panel gets the song path from `Files::song`, not from the session. The sidebar's "Batch export..." sets `Files::batch_request`; the app starts `ExportPanel::start_batch`.
- Tests: `apps/gui/src/export_settings.rs`, `tests/export_playback.rs` (0 xruns while a 400 s export runs, null backend paced at real time), `apps/gui/tests/export_panel.rs`.

## Export per-track sessions (M4-26, `export_track.rs`)

`track_session(&Store, &Path) -> Session` (read-only; default when none, unreadable or only a relink candidate; file I/O, off the UI thread) and `track_view(Session) -> View` (speed and pitch of the session, so the GUI's `OptsExt::settings` reads a track like the window's view). `ExportOpts` gained `apply_volume: bool` (SPEC-EXP-004) and `rate: Option<u32>` (`EXPORT_RATES` = 44.1, 48, 88.2, 96 kHz). GUI: `export_settings::track_settings` builds one `Settings` per playlist track (the open song keeps the window's values); `ExportPanel::start_batch(view, tracks, store, open)`; the Export tab has "Apply volume to export", the rate choice and a Browse button (`dialog::pick_folder`, helper thread).

## Playlists (M4-20a)

`playlist.rs` (SPEC-SESS-025, PLAY-010 AC4): `Nav` (`view.aux.nav`, so both frontends carry it with the `View`; the GUI copies it across `new_view`) wraps `session::Playlist` with `current`, `sel` (the window's selected row), `request`, `file` (the `.m3u`) and `dirty`.
- `Nav::from_file(m3u)`, `save(file)`, `add(path)`, `add_titled(path, title)`, `remove(i)`, `reorder(from, to)`, `move_selected(up)` (`current`, `sel` and a pending `request` follow their tracks), `note_opened(path)` (a song opened by hand sets or clears `current`).
- `apply(Event::SongEnded)` calls `on_song_ended()`: with auto-advance on, `request` = the next playable track (missing ones are skipped; wraps with `loop_playlist`). `Action::Track(fwd)` (`step`) does the same for the keys and works with auto-advance off; it sets `view.msg` ("last track", "no playlist") when it cannot move. `select(i)` is a click on a row (a missing track is refused).
- The frontend polls `take_request() -> Option<PathBuf>` (it makes the track current) and loads that song with its own session: speed, pitch, loop and EQ come from that session, so a track change resets what the last track had (a track without a session gets the defaults).
- Keys: `Ctrl+N` / `Ctrl+P` next / previous in the window (`gui_keys.rs`) and in the terminal (`tui_map`). The list's `Ctrl/Shift+Up/Down` reorder keys are not in the table (they would clash with pitch): the sidebar list takes them while one of its rows has the focus.
- Terminal: `lento play --playlist FILE` (conflicts with FILE and `--session`) plays the tracks in turn on one engine; `--start`, `--paused`, `--loop @name` and the trainer flags apply to the first track only. `run_loop` returns when `aux.nav.request` is set; `play::run` loads the next track (an undecodable one is marked missing and skipped).

### Playlists in the window (M4-20b)

`apps/gui/src/playlists.rs` draws the sidebar's "Playlists" section from `view.aux.nav`: Add / Import / Save / Export buttons (dialogs and m3u I/O on `Files::spawn_list` helper threads), "Play the next track" and "Loop the playlist", and a row per track (click plays it, `x` removes, a missing file is greyed and still removable, `> ` marks the current one). A file dropped on the sidebar is added, a dropped `.m3u`/`.m3u8` replaces the list. `Files::tick` polls `nav.take_request()` and opens that song; `Files::switch` carries `nav` across `new_view` and, for a song of the list, starts from its own session with default speed and pitch (reset on track change). `Ctrl/Shift+Up/Down` on a focused row reorder (`keys::take` leaves them to the list while a row has the focus; elsewhere they stay pitch keys). The "Batch export playlist" menu entry is left to M4-18.
||||||| fc0f0b1
## Stage mode (`stage.rs`, M4-19)

`Stage { on }` (`toggle`, `leave() -> bool`, the GUI draws the stage layout in place of the normal regions, so leaving restores the layout; the saved `Shell` is never changed). The status message is shown on one line under the readouts. Sizes: `MIN_TARGET` 88 px, `NUMERAL` 64 px, `LABEL` 32 px (SPEC-GUI-003). Text helpers: `speed_text`, `pitch_text`, `loop_name(&Session)` (active saved loop). Keys: `F11` = `UiAction::ToggleStage` (`Code::F(11)`), `Esc` = `UiAction::LeaveStage`. The GUI only binds `Esc` while stage mode is on and no overlay (help, settings, prompt, rename) is open, so `Esc` there keeps its old meaning. `Ctrl+B` / `Ctrl+D` do nothing in stage mode. No engine state.

## Terminal effect keys (`tui_mix.rs`, M4-22)

`tui_map` asks `tui_mix::tui_mix(char) -> Option<MixAction>` for plain keys: `b` process bypass, `e` EQ bypass, `k` channel mode, `z`/`Z` volume -/+1 dB (`f` is "follow" in the GUI), `j`/`J` balance -/+10, `u`/`i` speed 50 %/75 % toggle, `y` pitch toggle, `Y` reset song, `! @ # $ % ^` the six built-in EQ presets. `Alt+digit` stays "go to marker n" in the terminal, so the user preset slots (`RecallPreset`/`StorePreset`) have no terminal key. `tui_mix::mix_status(&View) -> Option<String>` is the one-line status (`eq on  left  bal -10  vol +1.0 dB  BYPASS`), `None` while all is neutral; `status_text` is the same line always. A test checks that every GUI action but the user slots has a terminal key.

## Playback extras (M4-25)
- `MixAction::ToggleFormant` (stored in `session.playback.formant`; `mix_commands` sends `SetFormant`). `MixState::rewind_default` (config `[playback] rewind_on_stop`) and `View::rewind_command()`: the song's own non-zero `rewind_on_stop_s` wins; `restore` always sends it.
- `Pr` gains `gap_loop` (gap = loop length in output seconds, stored as `practice.gap_unit = "loop"`), `start_delay`, `loop_count`; `practice_commands` sends `SetStartDelay`/`SetLoopCount` always. `set_practice` keys: `gap loop`, `delay`, `passes`. `View::sync_gap()` resends `SetGap` when the loop or speed changed (call once per frame, like `sync_grid`).
- `Flags` gains `rewind_on_stop`, `start_delay`, `loop_count`, `formant`.

## Stems (`stems.rs`, M5-08a)
- Cache key is `fast_id` + `Backend::cache_model()` (`fake-N`, `external-demucs-<model>`, ...); a cache hit needs no tool on `PATH`.
- `finish()` returns `(SongStems, Option<cache warning>)`; cancel gives "Stem splitting was cancelled." and no cache files.
- `Backend::Builtin(id)` builds `OnnxSeparator` from the downloaded model (`ModelStore::default_location()`); errors are user-facing: unknown model, "not downloaded (N MB)... `lento stems download ID`", onnxruntime missing (`StemError::Unavailable` text). Cargo feature `onnx` (default) passes through to `lento-stems`; off = "not available in this build". `open`, `finish`, `tracks` and `ModelDownload` do file/network I/O or allocate: not on the UI thread.
- M5-16 changes the engine/export sharing: only `stem_tracks` should change.
- `candidates()` and `find_cached(cache, fast_id, backends, model)` are the shared cache look-up (CLI and GUI); `open_in`/`start_in` take an explicit `Models` dir; `Backend::FakeSlow(n, ms)` is a test backend with a per-chunk delay. `session::load_stems(engine, view, tracks, names, model)` is the one route into the engine (used by `restore` and the GUI).
