# M3 AC audit (MVP ACs of SPEC-GUI-001/002/010/011/012/013/015/020/030, SPEC-PLAY-012, SPEC-INPUT-001/011)

**Written 2026-11-16 (M3-12), before the owner exit test.** Statuses: TESTED (test name and file), DEFERRED (owner agreement; both DEFERRED items below are the owner's decision of 2026-11-16), MANUAL (an item in the checklist at the end), GAP (no test or no behaviour; proposed fix issue above the table). `[v1]` ACs are not audited.

## Gaps (proposed small fix issues, for the orchestrator)

| id | gap | proposed fix |
|---|---|---|
| **G1** (FIXED) | **A loop made in the window is never stored in the session** (found by the S1–S7 scenario). `control::sync` writes `temp_loop` only when `view.aux.keyed` is set, and only the terminal player sets it; the window sets neither `keyed` nor `dirty` for keys and drags, so the loop (and the autosave of any key change) is lost on close. Speed, pitch and markers do come back (the final save runs `sync`). **Blocks S7 ("the current loop is restored").** | In `App::show`, set `aux.dirty = aux.keyed = true` where a key or a mouse gesture is applied (as `apps/cli/src/play/mod.rs:153` does). Then remove the `ignore` of `scenario::s7_the_loop_is_restored_after_reopening` (it is the test for it). About 5 lines. |
| G2 (FIXED) | SPEC-GUI-002 AC3: `Ctrl+=` / `Ctrl+-` now zoom about the playhead (`UiAction::ZoomIn`/`ZoomOut`); wheel, Ctrl+wheel and pinch tested. | G/keys.rs::ctrl_equals_and_minus_zoom_about_the_playhead; G/mouse.rs::{ctrl_wheel_zooms_about_the_pointer, plain_wheel_scrolls_without_zooming, pinch_zooms_about_the_pointer}. |
| G3 (FIXED) | SPEC-GUI-013 AC2: a click inside a saved loop in the overview (not near a marker) recalls it (`Gesture::RecallLoop`, `View::recall_loop_id`). | G/slots.rs::overview_click_on_a_named_loop_recalls_it. |
| G4 (FIXED) | SPEC-GUI-015: quality, crossfade, pre-roll and count-in reach the engine; the saved nudge step now drives the plain arrow nudge (`Aux::nudge_step`; Shift stays 100 ms and Ctrl 1 ms, the spec leaves their relation open). | G/settings.rs::{quality_reaches_the_engine, crossfade_reaches_the_engine, pre_roll_and_count_in_reach_the_engine, the_nudge_step_sets_the_arrow_nudge}. |
| G5 (FIXED) | SPEC-GUI-030 AC4: nothing sets `style.animation_time` to 0, so egui's default 83 ms hover and fade animations run; "reduced motion" has no source (egui does not report it). | Set `animation_time = 0.0` (the only allowed animations are the playhead and the trainer progress); test the style. |
| G6 (FIXED) | SPEC-GUI-010 AC3: resize cursor over the flags. | G/mouse.rs::hovering_a_loop_flag_sets_the_resize_cursor. |
| G7 | SPEC-INPUT-001 AC1: GUI has no key for `toggle-bypass` (DEFERRED, below) and no command entry; the other unbound actions (EQ, volume, next/prev track, export, stage) belong to v1 features that do not exist yet. | None for 0.1. |

## Paths

CT = crates/control/src/ (unit tests in the same file); CTT = crates/control/tests/playhead_live.rs; G = apps/gui/tests/; GK = apps/gui/src/keys.rs; SC = apps/gui/tests/scenario.rs (new in M3-12); PT = apps/cli/src/play/tests.rs; WT = crates/control/src/wave_tests.rs.

## Audit table

| AC | status | test / note |
|---|---|---|
| GUI-001 AC1 (all regions at 1280×720, no scrolling) | TESTED | G/shell.rs::regions_are_present_and_status_shows; G/transport.rs::deck_has_all_controls_at_44px, status_line_shows_all_fields; G/trainer.rs::the_summary_shows_the_restored_settings (trainer card), G/slots.rs::save_shows_the_name_in_a_slot_and_recall_sets_the_loop (header slots). Known: at 800 px the practice row overflows (backlog; AC2 is `[v1]`) |
| GUI-002 AC1 (overview < 2 s, fills progressively) | TESTED | WT::overview_appears_within_2_s_and_fills_progressively; the 5-minute drop → sound figure is in the timings below |
| GUI-002 AC2 (60 fps on a 10-minute song) | MANUAL | M2 in the checklist. Headless proxies: G/waveform.rs::frame_time_for_1920_columns_and_mesh (loose bound) and the p99 frame time below |
| GUI-002 AC3 (wheel, Ctrl+wheel, pinch zoom; Ctrl+= / Ctrl+-; 1 ms/px to whole song) | TESTED | CT/viewport::zoom_range_is_whole_song_to_1ms, zoom_keeps_point_under_cursor_fixed; G2 tests above |
| GUI-002 AC4 (follow at 1/3, pause on drag, key toggle) | TESTED | CT/viewport::follow_keeps_playhead_at_one_third, follow_pauses_on_user_scroll_and_resumes_on_play; G/waveform.rs::follow_places_playhead_at_one_third_when_zoomed; `F` row: CT/gui_keys::every_row_resolves_to_itself, GK::bindings_plan_commands |
| GUI-002 AC5 (zoom to loop / song) | TESTED | CT/viewport::zoom_to_loop_and_song; `Z`/`Shift+Z`: CT/gui_keys::spec_rows |
| GUI-002 AC6 (latency-compensated playhead) | TESTED | CT/playhead/tests (11 cases, e.g. extrapolates_at_the_speed, loop_wrap_snaps_and_b_clamps); CTT::estimate_follows_the_engine_within_5_ms_at_60_hz. Real device: PLAY-012 AC1 below |
| GUI-010 AC1 (drag makes the loop, loop on, play from A) | TESTED | G/mouse.rs::drag_makes_a_loop_at_the_pressed_pixels, drag_right_to_left_orders_the_edges; SC (drag in the full window) |
| GUI-010 AC2 (release within 3 px is a click) | TESTED | G/mouse.rs::click_seeks_and_makes_no_loop; CT/mouse::click_seeks_without_snapping |
| GUI-010 AC3 (flags draggable; resize cursor) | TESTED | G/mouse.rs::flag_drag_moves_one_edge, hovering_a_loop_flag_sets_the_resize_cursor |
| GUI-010 AC4 (Shift+drag extends; Alt+drag pans) | TESTED | G/mouse.rs::shift_drag_extends_the_loop, alt_drag_pans_without_a_loop |
| GUI-010 AC5 (snap to the grid; Ctrl disables) | TESTED | G/mouse.rs::drag_snaps_to_the_grid_and_ctrl_disables_it (`[v1]` marker and zero-crossing snap not audited) |
| GUI-010 AC7 (A and B buttons) | TESTED (pending merge of `agent/M3-17-ab-buttons`; already in this branch's base) | G/transport.rs::a_and_b_buttons_set_the_loop_at_the_playhead |
| GUI-011 (drag, wheel, arrows, ± buttons, double-click reset, typed entry, ring and badge) | TESTED | G/values.rs::dragging_the_number_changes_speed_on_the_log_scale, arrows_when_focused_and_wheel, plus_minus_and_quick_buttons, double_click_resets, double_click_on_the_dial_resets_speed, typed_speed_syntax, typed_speed_is_clamped, pitch_semitones_and_cents, badge_shows_only_when_not_default; the ring is in practice_row_snapshot (G/values.rs) |
| GUI-012 (Ctrl+O, drop, `slowdown-gui FILE`) | TESTED (drop, FILE); dialog MANUAL | G/files.rs::dropping_a_file_loads_it; FILE: `App::new(.., file)` as `main` calls it, G/transport.rs::play_pause_and_readout_follow_the_engine; Ctrl+O is bound (CT/gui_keys::spec_rows, GK::bindings_plan_commands); the portal dialog itself is in the checklist (M5). Also G/files.rs::a_bad_file_is_a_message_and_the_old_song_stays |
| GUI-013 AC1 (diamond flags, labels, rename, drag, delete) | TESTED | G/markers.rs::diamond, labels_are_drawn, double_click_renames, drag_moves_and_keeps_time_order, context_menu_deletes, m_adds_a_marker_at_the_playhead_and_marks_the_session_dirty |
| GUI-013 AC2 (overview click seeks to marker or named loop) | TESTED | G/markers.rs::overview_click_on_a_marker_seeks_to_it; G/slots.rs::overview_click_on_a_named_loop_recalls_it |
| GUI-013 AC3 (slot buttons, recall, rename, delete) | TESTED | G/slots.rs::save_shows_the_name_in_a_slot_and_recall_sets_the_loop, rename_through_the_context_menu, delete_through_the_context_menu_keeps_the_temporary_loop, empty_slot_recall_is_a_message_only, overwrite_replaces_the_loop_with_the_current_one, saved_loops_come_back_after_reopening |
| GUI-015 output device, theme, playhead offset | TESTED | G/settings.rs::the_header_button_opens_the_window, a_theme_change_is_saved_and_snapshotted, the_offset_reaches_the_estimator_and_the_file_keeps_its_other_content (device is free text applied on restart; backlog) |
| GUI-015 quality, loop crossfade, pre-roll, count-in defaults, nudge steps | TESTED | G/settings.rs (G4 tests above) |
| GUI-015 UI scale | TESTED | `scale_is_clamped` in apps/gui/src/theme.rs (75–200 %); scale field is file-only plus the settings slider (G/settings.rs snapshots) |
| GUI-015 buffer size | DEFERRED | owner agreed 2026-11-16 (M3-11 note) |
| GUI-015 playhead-offset test click | DEFERRED | owner 2026-11-16, "sure", "can wait" |
| GUI-020 AC1 (each binding triggers its action; none while a text field is edited) | TESTED | GK::bindings_plan_commands (every `gui_bindings()` row plans its commands), adapter_table; CT/gui_keys::every_row_resolves_to_itself, no_key_is_bound_twice, spec_rows; G/keys.rs::speed_keys_step_the_view, no_shortcuts_while_a_text_field_has_focus, a_focused_button_does_not_block_shortcuts; G/markers.rs::keys_map_to_marker_actions; SC (Space, `-`, ↑, ⇧↑, M, Tab, → through the window). Per-binding tests check command counts, not values (backlog) |
| GUI-020 rows `B` (process bypass) | DEFERRED | owner 2026-11-16; no `Action` yet. `E` is `[v1]` |
| GUI-020 AC2 (arrows nudge when a point is selected, else seek) | TESTED | SC (Tab, → nudges A by exactly 10 ms in the window); G/keys.rs::tab_selects_a_loop_edge_and_leaves_no_widget_focused; G/transport.rs::seek_buttons_move_the_readout; PT::tab_selects_and_arrows_nudge_with_the_spec_steps (same planner) |
| GUI-020 AC3 (`?` overlay) | TESTED | G/keys.rs::question_mark_opens_help_and_escape_closes_it; CT/gui_keys::help_lists_the_table |
| GUI-030 AC1 (dark not black, light, high contrast; default follows the desktop) | TESTED | theme.rs::dark_is_deep_grey_not_black, system_choice_follows_desktop; G/shell.rs::snapshot_dark, snapshot_light, snapshot_high_contrast |
| GUI-030 AC2 (tokens; state never by colour alone) | TESTED (tokens, loop flags, marker diamonds); MANUAL (no red/green pair) | one `Tokens` table in theme.rs; G/waveform.rs::snapshot_loop_dark/light/high_contrast (tint plus A/B flags), G/markers.rs::diamond; the red/green check is a look at the snapshots (checklist M7) |
| GUI-030 AC3 (≥ 44 px; scale 75–200 %; HiDPI) | TESTED (44 px, scale); MANUAL (HiDPI) | G/shell.rs::primary_controls_are_at_least_44px; G/transport.rs::deck_has_all_controls_at_44px; theme.rs::scale_is_clamped; HiDPI in the checklist (M6) |
| GUI-030 AC4 (no animation but playhead and trainer; reduced motion) | TESTED | G/theme::no_widget_animations (`animation_time = 0`, G5). Reduced motion needs no source: nothing else animates |
| PLAY-012 (30 reports/s) | TESTED | engine position events: crates/engine tests (M1); CTT::estimate_follows_the_engine_within_5_ms_at_60_hz |
| PLAY-012 AC1 (±20 ms, loopback) | MANUAL | M1 in the checklist (`docs/testing/playhead-loopback.md`) |
| PLAY-012 AC2 (manual offset −500…+500 ms) | TESTED (Bluetooth MANUAL) | CT/playhead/tests::offset_is_clamped_and_subtracted_while_playing, offset_applies_when_paused_too, offset_never_draws_outside_the_loop; G/settings.rs::the_offset_reaches_the_estimator_and_the_file_keeps_its_other_content. A real Bluetooth headset is M4 |
| INPUT-001 AC1 (every action reachable in GUI and TUI) | TESTED (MVP actions); DEFERRED (bypass); GAP (see G7) | GK::bindings_plan_commands, PT key tests; `toggle-bypass` is the owner's deferred row; EQ, volume, export, track and stage actions are v1 |
| INPUT-001 AC2 (an impossible action does nothing and says so) | TESTED | G/transport.rs::loop_without_a_region_is_refused_with_a_message; G/slots.rs::empty_slot_recall_is_a_message_only, save_is_off_without_a_loop; G/trainer.rs::the_trainer_needs_a_loop; G/files.rs::a_bad_file_is_a_message_and_the_old_song_stays |
| INPUT-001 AC3 (values clamped like their controls) | TESTED | G/values.rs::typed_speed_is_clamped; value.rs::typed_speed_is_clamped_with_a_message; CT/viewport::non_finite_input_is_ignored |
| INPUT-011 (page-turner pedals through the default map) | TESTED (keys); MANUAL (pedal) | CT/gui_keys::spec_rows (PageDown = toggle-play, PageUp = play-from-last-start); CT/key_tests::tui_bindings_are_unchanged (TUI); the physical pedal is M3 |

## Stories S1–S8

| story | status | test |
|---|---|---|
| S1 open by drop, waveform | TESTED | SC::s1_to_s7_open_slow_loop_nudge_pitch_keys_close_reopen (drop, plays, waveform drawn); G/files.rs::dropping_a_file_loads_it; timings below |
| S2 speed 70 % | TESTED | SC (six `-` presses give 70 %); the engine side: crates/engine and crates/dsp tests (M1) |
| S3 loop by drag | TESTED | SC (drag, loop on, `a < b`) |
| S4 nudge ±10 ms | TESTED | SC (A moved by exactly 10 ms, B unchanged) |
| S5 pitch | TESTED | SC (+2 semitones, +5 cents, speed unchanged) |
| S6 keys | TESTED | SC (Space, `-`, ↑, ⇧↑, M, Tab, →) |
| S7 restored on reopen | TESTED | SC::s7_the_loop_is_restored_after_reopening (G1 fixed: keys, gestures and buttons set `aux.dirty`/`keyed`). Before the fix: | SC restores speed 70 %, pitch +2/+5, the marker through a dropped App and a second App on the same store. The loop is not restored: G1; `scenario::s7_the_loop_is_restored_after_reopening` (`#[ignore]`) fails until it is fixed. M2-era session tests (PT::m2_11_end_to_end_scenario_is_restored_on_reopen, G/files.rs::reopening_restores_speed_pitch_loop_markers_and_grid) start from a stored session, so they did not see G1 |
| S8 CLI render | TESTED | (M1, M1-ac-audit.md) apps/cli/tests/cli.rs::render_writes_the_expected_length; crates/render/tests/render.rs::spec_exp_001_length_exact_at_several_speeds |

## Snappy exit criterion: timings

Measured by `apps/gui/tests/timings.rs::snappy_timings` (`#[ignore]`), run with `cargo test --release -p slowdown-gui --test timings -- --ignored --nocapture` on the vps (4 cores, Debian, lavapipe software Vulkan, null audio backend, release profile). The song is a generated 5-minute stereo 44.1 kHz WAV, the window 1920×1080. A frame is `Harness::step`: layout, widgets and the engine pump, **without GPU submission**.

Two runs on 2026-11-16, the vps shared with other agents' builds and checks (4 cores; load average 15 to 19 during run 1, 4 to 7 during run 2). The vps cannot give a quiet-machine number, so the criterion is **not signed off**: only the first three rows pass, and the p99 row needs the owner's machine.

| criterion (M3.md) | target | run 1 (heavy load) | run 2 (load 4 to 7) | verdict |
|---|---|---|---|---|
| cold start to the first frame (engine, app, renderer, one frame; no window or compositor) | < 500 ms | 254 ms | 215 ms | pass (headless; a real window adds the compositor and the GPU device: owner) |
| drop to `Playing` for a 5-minute song (null backend; decode, session lookup, engine load, start) | < 1 s | 124 ms | 37 ms | pass (headless; real device start-up: owner) |
| key to changed frame (kittest) | within 1 frame | 1 frame (worst of 100 presses) | 1 frame | pass; the frame itself took p99 31 ms / 14 ms under load |
| frame time p99, 1920 px, playing, 600 frames | < 4 ms | mean 7.3, p99 114, max 904 ms | mean 2.0, p99 19, max 43 ms | **not shown**: the mean is under 4 ms in run 2, but contention spikes dominate p99. Needs the owner's machine, or a quiet vps (rerun the ignored test); note that `step` excludes GPU submission |

The frame-time spikes may also be real work (a frame that rebuilds the whole waveform mesh each frame is a known nit, M3.md backlog under M3-06a). If the owner's p99 is over 4 ms, profile before the release.


## Manual checklist for the owner

**Owner result 2026-11-25:** the manual checklist and the S1–S8 exit test **passed, except M5 (Ctrl+O / Open does not open a file)**, the known bug M3B-03. Drop and `slowdown-gui FILE` work. The p99 frame-time measurement is **skipped** (owner, 2026-11-25).

Record the result next to each item (device, numbers, date).

- [ ] **M1 loopback ±20 ms** (PLAY-012 AC1): follow `docs/testing/playhead-loopback.md` at 50, 100 and 150 % on your device. Pass: median and worst error within ±20 ms.
- [ ] **M2 60 fps, 10-minute song** (GUI-002 AC2): play a 10-minute file in `slowdown-gui` at 1920 px; the playhead moves smoothly; zoom and scroll stay smooth. Optional: `WGPU_BACKEND=vulkan` and a frame counter from your compositor.
- [ ] **M3 page-turner pedal** (INPUT-011): with a keyboard-type pedal, PageDown plays and pauses, PageUp plays from the last start point, with no setup.
- [ ] **M4 Bluetooth offset** (PLAY-012 AC2): with a Bluetooth headset, set `playhead_offset_ms` (try +150 to +250) in the config file until the playhead matches the sound.
- [ ] **M5 open dialog** (GUI-012): Ctrl+O opens the portal file dialog and a chosen file opens and plays.
- [ ] **M6 HiDPI** (GUI-030 AC3): on a HiDPI screen the window is sharp and 44 px controls stay usable at UI scale 75 % and 200 %.
- [ ] **M7 colour** (GUI-030 AC2): look at dark, light and high contrast: loop and markers are readable without telling colours apart; no red/green pair carries state.
- [ ] **M8 cursor and feel** (GUI-010 AC3, Snappy): the pointer turns into a resize cursor over the A and B flags; keys and clicks respond at once; start-up and drop → sound feel instant on the real GPU and sound card.
- [ ] **Exit test S1–S8 in `slowdown-gui`** (S8 with the CLI):
  1. **S1** drop a WAV, FLAC, MP3, OGG and M4A in turn (or use Ctrl+O and `slowdown-gui FILE`); each plays within about 1 s and shows a waveform; a text file gives a clear error and the old song keeps playing.
  2. **S2** set 70 % by the dial, by `-`/`=`, and by typing; change it while playing: no gap. Try 50 %: the pitch is unchanged by ear.
  3. **S3** drag a loop on the waveform; it repeats without a click. Also `[` and `]`, and the A and B buttons.
  4. **S4** Tab to A, then ←/→ (10 ms), Shift+←/→ (100 ms), Ctrl+←/→ (1 ms); the next pass uses the new edge. Zoom with the wheel.
  5. **S5** ↑/↓ for semitones, Shift+↑/↓ for cents; ±12 semitones, quality fine up to ±5.
  6. **S6** run a whole practice session with the keyboard only (Space, `-`/`=`, `L`, `[`/`]`, Enter / Shift+Enter, Home/End, ←/→ seek 2 s, Shift 10 s); `?` shows the list.
  7. **S7** close the window, reopen the song (drop, recent list, or `slowdown-gui FILE`): speed, pitch, **loop** (needs G1 fixed), markers and saved loops are back; move the file and answer the relink question.
  8. **S8** `slowdown render in.mp3 -o out.flac --speed 70%` writes a file about 1/0.7 as long; a missing input exits non-zero.
