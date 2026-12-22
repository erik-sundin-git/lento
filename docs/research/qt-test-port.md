<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Q15: egui test inventory against the Qt GUI

Source: the `apps/gui/tests/gui/` modules (24 files, one binary) and `apps/gui/tests/timings.rs`.
Qt tests: `apps/gui-qt/tests/gui-qt/` (Rust presenter tests, `qml/**/tst_*.qml`, goldens).
Groups: **(a)** covered by a Qt test, **(b)** behaviour in `lento_control`, tested there,
**(c)** egui-only rendering or details, **(d)** not covered (ported in `q15.rs` unless noted).
Names are abbreviated; "tst_x" is a QML file under `tests/gui-qt/qml/`.

## Per egui module

| egui module | (a) Qt test | (b) control | (c) n/a in Qt | (d) not covered |
|---|---|---|---|---|
| a11y | `tst_shell`/`tst_pages`/`tst_stems` "accessible names" | - | AccessKit tree and node roles (Qt: QAccessible, Q16) | - |
| export_panel | `q11.rs` request/report/model; `player.rs` export worker + cancel; `tst_pages` export page | `control::export` | snapshots | replace-after-yes, loop x4 length: **ported** |
| files | `player.rs` relink yes/no, failed open; `files.rs` recent/playlist/drop; `tst_sidebar` | `control::session` | egui drop events | close saves session, Ctrl+S: **gap (ignored)**; "reopen restores speed/pitch/loop" is only the relink case |
| first_run | `tst_shell` first-run hint; `q11.rs` dismiss saved | - | - | - |
| keys | `keys.rs`, `tst_keys` (filter, text fields, help, Esc) | `control::gui_keys` tests | egui focus ring | Tab edge select + 1 ms nudge: **ported**; speed keys, zoom keys (window-level, `tst_keys` + `tst_shell`) covered |
| loops_panel | `loops.rs` rows, edits, undo flag; `tst_loops`; golden | `control::loop_edit`, `undo` | snapshots | Ctrl+Z / Ctrl+Shift+Z: left (needs a window action, see Left) |
| markers | `loops.rs` hit test, click seek, drag, rename, esc.; `tst_loops` 1-6 | `control::actions` | labels drawn (golden) | key map to marker actions, next/prev, go-to: **ported** |
| menu | `tst_shell` menus, greyed entries | `control::menu` | snapshot | - |
| mix | `pages.rs` mix values/toggles/presets; `tst_pages` | `control::mix` | meter drawing, snapshots | user preset slot store/recall, meter + clip light: left |
| mouse | `wave_input.rs`, `tst_wave_input`, `wave.rs` | `control::mouse` | cursor shape, pinch (egui touch) | - |
| panels | `tst_shell` regions, resize, widths; `presenter.rs` widths saved | - | sheet/drawer 800 px layout (egui adaptive) | user EQ presets file: left |
| playlists | `files.rs` list ops, `player.rs` auto-advance, missing grey, step; `tst_sidebar` | `control::playlist` | - | - |
| scenario / scenario_m4 | pieces: `player.rs`, `files.rs`, `loops.rs`, `stems.rs` | - | whole-window scripts | S14 loop x4 export: **ported (wav)**; S1-S7 and S9-S13 reopen: **gap** (no session save) |
| settings | `q11.rs` values clamped, config edits, async save; `tst_pages` dialog | `config` crate | - | quality, crossfade, pre-roll, count-in, nudge step, offset **reach the engine**: **gap** (no Qt path; see Gaps) |
| shell | `tst_shell`, `smoke.rs`, goldens | - | header buttons removed (egui) | - |
| slots | `loops.rs` named loops; `tst_loops` 7 | `control::slots` | - | empty-slot recall, save without loop, slot key recall: **ported** |
| stage | `stage.rs` golden; `tst_shell` stage tests (F11/Esc, 64 px) | `control::stage` | snapshots | Ctrl+B / Ctrl+D inert in stage, Esc ignored with settings open: left |
| stems_panel | `stems.rs` ac1-ac3 (split, cancel, cached, resplit, mixer, key), `tst_stems` | `control::stems`, `mixer` | snapshots | missing built-in model offer, download progress/cancel/failure text, stem export: left (see Left) |
| trainer / trainer_panel | `pages.rs` ranges, options, runs, gate steps + chime; `tst_pages` | `control::trainer_ui` | - | settings survive a reopen: **gap** (no session save) |
| transport | `player.rs` open/play/seek/speed/loop; `tst_shell` transport names | - | 44 px targets (QML sizes) | loop toggle without a region message, seek keys: **ported** |
| values | `tst_pages` (speed steps, clamp, typed, reset, badge) | `control::practice` | dial drag log scale (egui) | BPM typed / tap: **ported** (Q24: `player.rs` bpm tests, `tst_value_control`) |
| waveform | `wave.rs` columns, follow; `wave_view.rs` frame times, golden | `control::wave` | dim loop drawing (golden) | - |
| timings.rs | `wave_view.rs` `zoom_run_frame_times_stay_within_a_loose_bound` | - | - | - |

## Ported in `tests/gui-qt/q15.rs` (12 tests, 2 ignored)

| Qt test | egui source |
|---|---|
| `the_loop_toggle_without_a_region_is_refused_with_a_message` | transport `loop_without_a_region_is_refused_with_a_message` |
| `seek_keys_move_the_readout_by_their_step` | transport `seek_buttons_move_the_readout` |
| `marker_keys_add_navigate_and_the_session_is_marked_changed` | markers `m_adds_a_marker...`, `navigation_through_the_planner...`, `keys_map_to_marker_actions` |
| `ctrl_digit_goes_to_the_numbered_marker` | markers `keys_map_to_marker_actions` |
| `tab_selects_a_loop_edge_and_ctrl_arrows_nudge_it_by_one_ms` | keys `tab_selects_a_loop_edge...` |
| `an_empty_slot_recall_is_a_message_only` | slots `empty_slot_recall_is_a_message_only` |
| `saving_without_a_loop_is_a_message_and_saves_nothing` | slots `save_is_off_without_a_loop` |
| `a_saved_loop_is_recalled_by_its_slot_key_and_overwritten_by_a_new_one` | slots `save_shows_the_name_in_a_slot_and_recall...`, `overwrite_...` |
| `an_existing_export_is_replaced_only_after_a_yes` | export_panel `an_existing_file_is_replaced_only_after_a_yes` |
| `a_loop_times_four_exports_four_loop_lengths_in_wav` | scenario_m4 S14 (WAV only; FLAC/Ogg need `lento-decode`, not a dev-dependency) |
| `closing_the_window_saves_..._gap` (ignored) | files `closing_the_window_saves_the_session`, scenario `s7_the_loop_is_restored...` |
| `ctrl_s_saves_the_session_gap` (ignored) | files `ctrl_s_saves_the_session_and_the_song_is_listed_as_recent` |

## Gaps found (tests kept, ignored)

1. **No session save in the Qt app.** `Player` restores a session on open (Q12) but nothing
   calls `Store::save_for`: not on close, not for `Action::SaveSession` (a no-op in the planner,
   the window must handle it), so speed, pitch, loops, markers, trainer settings and the recent
   list never persist. Blocks egui parity for files `closing_the_window_saves...`,
   `ctrl_s...`, `reopening_restores...`, scenario S1-S7 / S9-S13, trainer `settings_survive_a_reopen`.
2. **Settings do not reach the engine at run time** (egui settings tests: quality, crossfade,
   pre-roll and count-in, rewind-on-stop (done, `loops.rs`), nudge step, estimator offset).
   `settings.rs` writes `[gui]`/`[playback]` config edits only; no test could be written
   without an API to call, so none is ignored-in-place. Needs a feature issue.

## Left (not ported, in value order)

Ctrl+Z / Ctrl+Shift+Z (window action `undo`/`redo`: needs QML `TestCase`),
stems: model download offer/progress/cancel/failure and stem-mix export, user EQ presets
(config file), mix meter and clip light, stage-mode key rules (Ctrl+B/D inert, Esc with settings
open, loop name shown), FLAC/Ogg length of S14, sheet layout at 800 px (egui-specific).
