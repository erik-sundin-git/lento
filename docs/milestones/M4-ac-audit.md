# M4 AC audit (`[v1]` ACs of the specs named in the M4 issues; stories S9-S17 and S19; `[v1]` rows of the feature inventory)

**Written 2026-12-01 (M4-23), before the owner exit test.** Statuses: TESTED (test path::name), DEFERRED (only where the owner already agreed; the decision is cited from `docs/milestones/M4.md`), MANUAL (an item in the checklist at the end), GAP (no test or no behaviour; proposed fix issue in the first table). MVP ACs of these specs were audited in M1 to M3; they are listed only where an M4 issue names them. This audit changed no product code.

## Gaps (proposed small fix issues M4-25 and up, for the orchestrator)

| id | gap | proposed fix |
|---|---|---|
| **G1** | **EXP-030 AC4 in the window:** "Batch export playlist..." (sidebar) gives every track the window's speed, pitch, EQ and channel mode; each track's own session is not applied (`lento batch` does apply it: `batch.rs::each_file_uses_its_own_session_for_named_loops`). Known since M4-18, "deferred to the audit" in M4.md; **no owner decision yet**. | Per track, load its session through `lento_session` and build `Settings` from it (as `apps/cli/src/batch.rs` does); explicit panel values override only when set. ~100 lines, or the owner defers it past M4. |
| **G2** | **SESS-024 / CLI-013:** `lento session reset FILE` and `--all` (delete the session after confirmation) do not exist (`SessionCmd` has show, set, export, import, edit). The GUI "Reset song" is there; the second, confirmed "delete the whole session" action exists nowhere. | `session reset FILE [--all] [-y]` over `Session::reset_song` and a store delete; a GUI File entry with a confirmation. ~120 lines. |
| **G3** | **PLAY-010 AC3 rewind on stop:** the engine does it (`Command::SetRewindOnStop`, tested) and the session has the field, but no setting reaches it: no config key, no Settings field, no CLI flag. | `[playback] rewind_on_stop` in config, a Settings field, sent on open. ~60 lines. |
| **G4** | **LOOP-013 AC1/AC2 start delay and loop count:** engine only (`SetStartDelay`, `SetLoopCount`, tested). The CLI has `--loop-count` (`render`, `play`); the GUI has no control for either, and no CLI flag for the delay. | Two number fields in the Loops & Markers drawer or Settings; `--start-delay` for `play`. ~80 lines. |
| **G5** | **PLAY-030 AC6 formant preservation:** engine and `Stretcher` trait only (`engine/src/audio/fx_tests.rs`, M4-13b); no GUI switch, no CLI flag, not in the session. | A checkbox in EQ & Mix, `--formant`, a session field. ~60 lines. |
| **G6** | **EXP-004 "apply volume to export":** only the CLI `--gain DB` exists. The GUI export panel has no such setting (and, backlog from M4-18, no sample-rate control and no Browse button for the folder). | One checkbox and one rate choice in the Export tab. ~60 lines. |
| **G7** | **DSP-040 live loudness:** the gain is measured and applied in export only (`--loudness`, M4-24). The spec says measured in the waveform scan and applied live; the follow-up is in the M4.md Backlog. | Owner call: build the follow-up (analysis + engine gain, ~250 lines, Opus for the engine part) or move it to M5/M6. |
| **G8** | **CLI-012 `--headless` and `--input-ipc-server`** (`[v1]` flags of `play`) do not exist; they only make sense with the IPC socket (INPUT-040, M6). | Move to M6 with the IPC work (owner OK needed); nothing in M4. |
| **G9** | **DSP-012 AC2 user presets:** 10 numbered slots work in the window (named "Preset n"), but there is no name edit and no unlimited named presets (backlog M4-12/15), and the terminal has no key to recall a user slot (M4.md Handoff session 9: "DEFERRED", the owner has not confirmed it). | Name edit in the preset menu; a prompt key in the terminal (`:eq-preset n`). ~100 lines, or the owner defers it. |
| **G10** | **LOOP-011 AC1 "gap equals loop length"** (`[v1]`, inventory row "Wait between loops"): no code or test found (the gap is seconds or beats). | A "= loop length" choice next to the gap field, resolved when the loop changes. ~50 lines. |
| **G11** | **Inventory "Save as MP3 shortcut":** none (Ctrl+E opens the Export tab, where MP3 is one click when the `mp3` feature is on). | Propose the owner drops it. |
| **G12** | **GUI-001 AC2 at 800x480:** with the bottom sheet open the drawer tabs are clipped at the top (M4.md Backlog, M4-14, still open). | Fix the sheet's top offset; add the snapshot at 800x480. ~30 lines. |
| **G13** | **Missing small tests (M4-19, M4-20 backlog):** `Ctrl+B`/`Ctrl+D` inert in stage mode, `Esc` ignored with settings open, `Ctrl+N`/`Ctrl+P` with a focused text field, the loop name shown in stage mode. | Four kittest cases in `apps/gui/tests/stage.rs` and `playlists.rs`. ~80 lines. |

**Known flakes and crashes (not gaps; for the owner).**
- `snapshot_light` in `apps/gui/tests/export_panel.rs` crashed once in `drop_in_place` under lavapipe (1 of 20 idle vps runs, M4.md Backlog M4-18). It is a software-Vulkan teardown crash, not a product bug seen elsewhere; if it returns, run that test alone with `VK_DRIVER_FILES=$LAVAPIPE_ICD` and file the lavapipe version; the other `snapshot_*` tests use the same path and did not crash. Treat a single crash as a rerun.
- `crates/control/tests/export_playback.rs` (no xruns during an export) is a known vps flake, about 1 in 20 under load (owner decision 2026-11-26, M4.md Owner decisions); a failure needs a rerun, not a fix, unless it also fails on the host.
- Real-time priority for the audio threads (ADR 0003) is an owner decision; playback can still drop out under full nice-0 load on all cores.

## Paths

CT = crates/control/src/ (unit tests in the same file); CTT = crates/control/tests/; DSPT = crates/dsp/tests/; ENG = crates/engine/src/audio/ and crates/engine/tests/; RT = crates/render/tests/; RBG = crates/render/src/background_tests.rs; DT = crates/decode/tests/; SE = crates/session/ (src tests and tests/store.rs); CLI = apps/cli/tests/; PT = apps/cli/src/play/tests.rs; G = apps/gui/tests/; SC4 = apps/gui/tests/scenario_m4.rs (new in M4-23); `mix.rs` without a prefix in the CT column is CT/mix.rs.

## Audit table

| AC | status | test / note |
|---|---|---|
| **DSP-001** AC1 (EQ follows the pitch shift) | TESTED | DSPT/chain_fx.rs::spec_dsp_001_ac1_eq_follows_the_pitch_shift |
| DSP-001 AC2 (EQ and volume heard within 50 ms) | TESTED | DSPT/chain_fx.rs::spec_dsp_001_ac2_eq_and_volume_are_heard_within_50_ms; ENG/fx_tests.rs::effect_settings_change_what_is_heard |
| DSP-001 AC3 (waveform shows the source) | TESTED | M3 (the overview reads the decoded `Pcm`, not the chain); G/waveform.rs |
| **DSP-002** AC1 (no click on a 100 ms sweep) | TESTED | DSPT/eq.rs::band_sweep_has_no_clicks, preamp_step_and_bypass_toggle_have_no_clicks; DSPT/matrix.rs::ac2_mode_and_balance_changes_ramp_without_clicks, ac2_mode_and_balance_changes_ramp_without_clicks |
| DSP-002 AC2 (no allocation on a parameter change) | TESTED | DSPT/eq.rs::process_and_changes_do_not_allocate; DSPT/matrix.rs::process_and_changes_do_not_allocate; DSPT/chain_fx.rs::effect_sweeps_do_not_allocate; ENG/fx_tests.rs::effect_changes_do_not_allocate |
| **DSP-010** AC1, AC3, AC4 (centres, ranges, steps, preamp) | TESTED | DSPT/eq.rs::layout_ranges_and_steps, peaking_band_gain_at_centre_and_one_octave_away; CT/mix.rs::eq_band_steps_snap_clamp_and_stay_optimistic |
| DSP-010 AC2, AC6 (shelves and peaking Q) | TESTED | DSPT/eq.rs::shelves |
| DSP-010 AC5 (+6 dB at the centre, under +3 dB an octave away) | TESTED | DSPT/eq.rs::peaking_band_gain_at_centre_and_one_octave_away |
| DSP-010 AC7 (44.1-192 kHz; bands above 0.45 x rate off) | TESTED | DSPT/eq.rs::shelves |
| **DSP-011** AC1, AC2 (bypass and all-zero are exact) | TESTED | DSPT/eq.rs::bypass_and_all_zero_are_exact; DSPT/chain_fx.rs::effects_back_at_neutral_null_against_the_input |
| DSP-011 AC3 (one toggle, band values kept) | TESTED | CT/mix.rs::bypass_keeps_band_values_and_toggles_back; G/mix.rs::bypass_buttons_reach_the_engine_and_keep_the_band_values |
| **DSP-012** AC1 (six built-in presets) | TESTED | CT/mix.rs::builtin_presets_apply_and_auto_preamp_follows_ac3; G/mix.rs::preset_menu_applies_the_six_builtins; SC4::s9_to_s13_... ("Bass boost" through the window, restored on reopen) |
| DSP-012 AC2 (10 numbered slots plus named presets, in the config) | TESTED (slots); GAP (named presets, G9) | CT/mix.rs::user_slots_store_and_recall; config tests/panels.rs::eq_presets_round_trip; G/mix.rs::user_slot_stores_and_recalls_through_the_menu; G/panels.rs::user_eq_presets_load_from_the_config_and_a_store_reaches_the_file. Terminal: no key for user slots (G9) |
| DSP-012 AC3 (auto preamp) | TESTED | DSPT/eq.rs::presets_auto_preamp_and_nearest_band; CT/mix.rs::builtin_presets_apply_and_auto_preamp_follows_ac3 |
| DSP-012 AC4 (CLI `freq:gain,...` to the nearest band) | TESTED | DSPT/eq.rs::presets_auto_preamp_and_nearest_band; CLI/render_flags.rs::gain_eq_and_user_presets_change_the_level |
| **DSP-030** AC1 (-1 dBFS ceiling with +12 dB EQ and volume) | TESTED | DSPT/limiter.rs::ac1_ceiling_holds_at_plus_24_db; DSPT/chain_fx.rs::spec_dsp_030_ac1_full_scale_with_eq_and_volume_stays_below_the_ceiling |
| DSP-030 AC2, AC3 (below the ceiling unchanged; look-ahead, release) | TESTED | DSPT/limiter.rs::ac2_signal_below_ceiling_passes_unchanged, ac3_lookahead_and_release_times |
| DSP-030 AC4 (gain-reduction meter, clip light above 6 dB) | TESTED | DSPT/limiter.rs::ac3_lookahead_and_release_times; crates/engine/tests/effects.rs::snapshot_shows_the_gain_reduction_at_plus_12_db; G/mix.rs::the_meter_shows_the_given_gain_reduction_and_the_clip_light_lights_above_6_db |
| DSP-030 AC5 (limiter off: hard clamp) | TESTED | DSPT/limiter.rs::ac5_off_clamps_to_full_scale; G/mix.rs::channel_modes_balance_volume_limiter_and_mono |
| DSP-030 AC6 (export uses the same limiter) | TESTED | RT/render.rs::spec_exp_003_bypass_and_limiter |
| **DSP-040** loudness, off by default | TESTED (meter, export gain); GAP (live, G7) | crates/dsp/src/loudness.rs::{reference_tone_reads_minus_23, tech_3341_case_4_both_gates, tech_3341_case_4_both_gates, silence_and_short_input_give_no_gain, reference_tone_reads_minus_23, k_weighting_is_derived_for_each_rate}; RT/effects.rs::spec_dsp_040_loudness_reaches_target_and_normalize_wins, spec_dsp_040_silence_gets_no_gain; CLI `--loudness` in CLI/render_flags.rs |
| **PLAY-001** AC2 (Opus, AIFF, ALAC, video audio tracks; HE-AAC/WMA clear error) | TESTED | DT/trims.rs::{opus_ogg, opus_pre_skip_longer_than_first_packet, aac_mp4_edit_list, aac_itunsmpb, aac_adts, matroska_end_padding, video_files_open_with_trimmed_audio, he_aac_implicit_sbr_is_refused, no_audio_track_and_wma_errors_are_clear}; DT/decode.rs::formats_decode_to_reference_length_and_offset (AIFF, ALAC); HE-AAC and WMA need FFmpeg: DEFERRED (owner, Needs-the-owner item 4, "approve defaults", 2026-11-25). S17 CDs: DEFERRED (item 5) |
| **PLAY-010** AC3 (rewind on stop) | TESTED (engine); GAP (no setting, G3) | ENG/extras.rs::stop_rewinds_from_the_last_start |
| PLAY-010 AC4 (song end: next track when auto-advance) | TESTED | CT/playlist.rs::ended_advances_and_stops_at_the_end; ENG/extras.rs::the_song_end_sends_song_ended_once; PT::spec_play_010_ac4_the_song_end_requests_the_next_track; G/playlists.rs::auto_advance_loads_the_next_track_with_its_own_session; SC4::s15_... |
| **PLAY-020** AC6 (speed preset keys toggle) | TESTED | CT/mix.rs::speed_and_pitch_toggles; CT/gui_keys.rs::spec_rows; CT/key_tests.rs::tui_bindings_are_unchanged (terminal `u`/`i`) |
| **PLAY-030** AC5 (pitch toggle) | TESTED | CT/mix.rs::speed_and_pitch_toggles |
| PLAY-030 AC6 (formant preservation, off by default) | TESTED (engine, off by default); GAP (no control, G5) | ENG/fx_tests.rs (formant on the playing one-channel engine, M4-13b) |
| **PLAY-042** (mono processing) | TESTED | DSPT/matrix.rs::{mono_processing_sums_to_both_ears, mono_processing_sums_to_both_ears}; G/mix.rs::channel_modes_balance_volume_limiter_and_mono ("Mono processing") |
| **PLAY-050** AC1 (+12 dB) | TESTED | CT/mix.rs::volume_goes_to_plus_12_and_mutes_below_the_floor; G/mix.rs::channel_modes_balance_volume_limiter_and_mono (14 steps up stop at +12); crates/engine/tests/effects.rs::effect_commands_are_clamped_and_echoed_in_order |
| PLAY-050 AC3 (volume not in exports) | TESTED | RT/render.rs::spec_play_050_ac3_volume_is_not_applied_to_exports |
| **PLAY-051** AC1, AC2 (balance formula; b = -100 silences a right-only sine) | TESTED | DSPT/matrix.rs::mode_and_balance_matrices_match_the_spec, ac2_balance_left_silences_a_right_only_sine; CT/mix.rs::balance_and_channel_mode; RT/effects.rs::spec_exp_003_ac1_balance_channel_mode_and_eq_apply |
| **PLAY-052** AC1 (each mode matches its matrix within 0.01 dB) | TESTED | DSPT/matrix.rs::mode_and_balance_matrices_match_the_spec, ac1_each_mode_matches_its_matrix_within_001_db |
| PLAY-052 AC2 (about 10 ms crossfade) | TESTED | DSPT/matrix.rs::ramp_takes_about_10_ms, ac2_mode_and_balance_changes_ramp_without_clicks |
| PLAY-052 AC3 (left/right/mono: one-channel stretcher) | TESTED | DSPT/chain_fx.rs::spec_play_052_ac3_mono_modes_stretch_one_channel, channel_mode_round_trip_swaps_engines_without_clicks |
| **EXP-001** AC1 (render vs live capture, now with effects) | TESTED | ENG/audio/render_vs_live.rs::render_with_effects_matches_live_playback; RT/effects.rs::spec_exp_001_ac1_effects_match_live_playback; DSPT/chain_fx.rs::spec_exp_001_ac1_eq_and_mono_render_matches_live |
| **EXP-002** (deterministic; Ogg/Opus/MP3 by round trip) | TESTED | RT/render.rs::spec_exp_002_repeated_exports_are_byte_identical; RT/effects.rs::spec_exp_002_effects_exports_are_byte_identical; RT/compressed.rs::spec_exp_002_same_input_same_output; RT/mp3.rs::spec_exp_012_tags_and_determinism |
| **EXP-003** AC1 (balance, channel mode, EQ apply) | TESTED | RT/effects.rs::spec_exp_003_ac1_balance_channel_mode_and_eq_apply; CLI/render_flags.rs::channel_swap_and_left_move_the_signal |
| EXP-003 AC3 (stereo unless a mono song) | TESTED | RT/render.rs::spec_exp_003_ac3_mono_song_exports_as_mono_stereo_stays_stereo. Spec gap H (mono modes feed both ears) is consistent: RT/effects.rs comment |
| **EXP-004** (volume only with a gain setting) | TESTED (render, CLI `--gain`); GAP (GUI setting, G6) | RT/effects.rs::spec_exp_004_volume_only_with_gain; CLI/render_flags.rs::gain_eq_and_user_presets_change_the_level |
| **EXP-011** AC1, AC2 (Ogg quality 0-10; Opus 32-256 kbit/s, 48 kHz) | TESTED | RT/compressed.rs::spec_exp_011_defaults_and_extensions, spec_exp_011_out_of_range_settings_are_errors, spec_exp_011_round_trip_length_pitch_and_resample; CLI/render_flags.rs::ogg_and_opus_are_written_with_their_bitrate_flags |
| EXP-011 AC3 (MP3 optional feature, clear error without it) | TESTED (with `--features mp3`; xtask runs it) | RT/mp3.rs::{spec_exp_011_without_the_feature_the_error_names_it, spec_exp_011_default_is_vbr_2, spec_exp_011_cbr_bitrate_within_5_percent, spec_exp_011_round_trip_exact_length_and_pitch}; CLI/render_flags.rs::mp3_needs_the_feature_and_works_with_it |
| EXP-011 AC4 (no AAC encoder) | TESTED | `Format` has no AAC variant (render pack); CLI/render_flags.rs::format_flag_conflicts_are_usage_errors; no dedicated test |
| **EXP-012** AC1 [v1] (tags in Ogg, Opus, MP3), AC2 (title suffix) | TESTED | RT/compressed.rs::spec_exp_012_tags_and_title_suffix; RT/mp3.rs::spec_exp_012_tags_and_determinism; RT/render.rs::spec_exp_012_tags |
| **EXP-021** AC1, AC3 (loop x N, up to 999, length formula) | TESTED | RT/looping.rs::spec_exp_021_ac1_ac3_up_to_999_passes_and_the_length_formula, passes_without_extras_are_exactly_the_loop, zero_passes_and_offline_are_refused; CLI/render_flags.rs::loop_count_is_a_repeat_and_the_trainer_renders_a_ramp; SC4::s14_... (loop x4 to FLAC and Ogg, decoded, +-1 ms) |
| EXP-021 AC2 (gap, count-in, pre-roll included) | TESTED | RT/looping.rs::pre_roll_starts_before_a_and_every_pass_adds_to_each, a_gap_lengthens_each_pass_by_its_output_time, the_count_in_ends_one_beat_before_a, the_count_in_keeps_time_at_other_speeds, pre_roll_plays_under_the_count_in_so_the_count_in_adds_count_times_beat_minus_pre_roll; CLI/session.rs::render_applies_repeat_pre_roll_gap_and_count_in (S16) |
| EXP-021 AC4 (trainer export) | TESTED | RT/looping.rs::spec_exp_021_ac4_trainer_export_renders_each_pass_at_its_speed, spec_exp_021_ac4_a_big_speed_change_lands_on_the_wrap, train_001_ac8_the_worked_example_has_the_right_passes_and_speeds. Known: ~750 frames short over a 50 to 100 % ramp (render pack; M4.md Backlog; the spec has no tolerance) |
| LOOP-002 (named for the exported wraps) | TESTED | RT/looping.rs::spec_loop_002_the_exported_wraps_have_no_click |
| **EXP-022** AC1 (fades 0-30 s), AC2 (peak normalise after the limiter) | TESTED | RT/effects.rs::spec_exp_022_ac1_fades_have_their_length_and_shape, spec_exp_022_ac2_normalises_the_peak_after_the_limiter; CLI/render_flags.rs::fades_and_normalize_shape_the_output |
| **EXP-023** (split by markers) | TESTED | RT/split.rs::{regions_run_marker_to_marker_and_the_last_to_the_end, names_use_the_marker_and_never_collide, one_file_per_region_with_the_right_content_and_length, names_differing_only_in_case_or_unsafe_characters_do_not_collide, an_existing_target_stops_the_split_before_anything_is_written}; CLI/render_flags.rs::split_markers_writes_one_file_per_region |
| **EXP-030** AC1 (batch from the CLI) | TESTED | CLI/batch.rs::quoted_globs_and_several_speeds_expand_to_one_output_each, same_stems_need_a_template_with_n |
| EXP-030 AC1 (batch from the GUI's playlist menu) | TESTED | RBG::a_failing_file_does_not_stop_the_batch; apps/gui/src/export_panel.rs unit test a_batch_names_files_with_the_track_number (the status "Batch exported 2 files") |
| EXP-030 AC2 (N jobs in parallel) | TESTED | CLI/batch.rs::one_job_and_four_jobs_give_identical_files (20x idle and load on the vps, M4-11 note in M4.md Progress) |
| EXP-030 AC3 (one failure does not stop the others; exit 8) | TESTED | CLI/batch.rs::one_corrupt_file_of_six_gives_five_outputs_exit_8_and_a_named_summary, an_existing_output_fails_only_its_own_file |
| EXP-030 AC4 (each file's own session) | TESTED (CLI); **GAP (GUI, G1)** | CLI/batch.rs::each_file_uses_its_own_session_for_named_loops |
| EXP-030 AC5 (several speeds in one run) | TESTED | CLI/batch.rs::quoted_globs_and_several_speeds_expand_to_one_output_each; CLI/render_flags.rs::a_speed_list_makes_one_output_per_speed |
| **EXP-031** AC1 (template fields) | TESTED | RT/render.rs::spec_exp_031_name_template; G/export_panel.rs (`exports_each_format_and_shows_the_suffixed_title`); apps/gui/src/export_settings.rs::names_come_from_the_template_and_the_title_shows_the_suffix |
| EXP-031 AC2 (never overwrite without a yes / `-y`) | TESTED | RT/render.rs::spec_exp_031_overwrite_and_input_rules; RBG::an_existing_file_needs_a_confirmation_and_is_kept_without_it; G/export_panel.rs::an_existing_file_is_replaced_only_after_a_yes; CLI/batch.rs::existing_outputs_are_kept_without_y_and_replaced_with_it |
| EXP-031 AC3 (output equal to input refused) | TESTED | RT/render.rs::spec_exp_031_overwrite_and_input_rules; CLI/batch.rs::an_output_equal_to_its_input_is_refused_and_the_input_survives |
| EXP-031 AC4 (temp file then rename; cancel leaves nothing) | TESTED | RT/compressed.rs::spec_exp_031_cancel_leaves_nothing; RT/mp3.rs::spec_exp_031_cancel_leaves_nothing; RBG::cancel_stops_within_a_second_and_leaves_no_file; CLI/batch.rs::ctrl_c_cancels_the_batch_and_leaves_no_partial_files |
| **EXP-040** AC1, AC2 (progress per second; cancel within 1 s) | TESTED | RT/render.rs::spec_exp_040_ac1_progress_is_reported_at_least_once_per_second, spec_exp_040_ac2_cancel_stops_within_one_second; RBG::progress_comes_at_least_once_a_second, cancel_stops_within_a_second_and_leaves_no_file |
| EXP-040 AC3 (GUI export in the background without dropouts) | TESTED (known vps flake) | CTT/export_playback.rs::playback_has_no_xruns_during_an_export; RBG::export_threads_run_at_a_lower_priority; G/export_panel.rs::exports_each_format_and_shows_the_suffixed_title. Flake: owner decision 2026-11-26 |
| **SESS-010** v1 fields (balance, channel mode, EQ, per-loop trainer progress and best, notes) | TESTED | SE/tests/store.rs::v1_fields_round_trip, spec_sess_010_ac2_every_field_round_trips, m3_file_migrates_additively; SC4::s9_to_s13_... (EQ and channel mode restored through the window). Notes have no window control (the spec asks for none) |
| **SESS-023** (recent files, 20, greyed when missing) | TESTED (MVP, named in M4-20) | G/panels.rs::sidebar_lists_the_library_sections; G/files.rs; SE/identity.rs |
| **SESS-024** (reset song keeps loops and markers) | TESTED (GUI and terminal key); **GAP (CLI and "delete the whole session", G2)** | SE/portable.rs::reset_keeps_loops_and_markers; CT/mix.rs::reset_song_keeps_loops_and_markers; CT/key_tests.rs (terminal `Y`) |
| **SESS-025** AC1 (each song keeps its own session) | TESTED | G/playlists.rs::auto_advance_loads_the_next_track_with_its_own_session; CT/playlist.rs::a_track_change_restores_that_tracks_speed_and_loop |
| SESS-025 AC2 (add, remove, reorder, save; m3u and m3u8) | TESTED | SE/playlist.rs::{add_remove_reorder_and_advance, parses_odd_files, latin1_fallback, write_is_relative_and_round_trips, file_round_trip_flags_missing}; CT/playlist.rs::m3u_round_trip_keeps_the_order, reorder_follows_the_current_track; G/playlists.rs::the_list_shows_the_tracks_and_reorders_with_keys, a_missing_track_is_greyed_skipped_and_removable. `.pls`/`.wpl`: DEFERRED (owner, item 6) |
| SESS-025 AC3 (auto-advance on/off, loop playlist) | TESTED | CT/playlist.rs::loop_playlist_wraps_and_auto_advance_off_stays; G/playlists.rs::clicking_a_row_plays_it_and_the_flags_toggle, ctrl_n_and_ctrl_p_step_through_the_list |
| **LOOP-003** AC5 (0.5 s audition after a nudge) | TESTED (the audition itself); GAP (no config key for the default-on setting) | CT/loop_edit.rs::audition_plays_half_a_second_then_returns, moved_point_names_the_nudged_edge. M4.md Backlog M4-16 |
| **LOOP-004** AC1-AC4 (halve, double, shift, undo/redo 50 steps, reset to start/end) | TESTED | CT/loop_edit.rs::{halve_and_double_move_b_and_doubling_stops_at_the_song_end, shift_keeps_the_length_and_stops_at_the_ends, reset_to_start_and_end}; CT/undo.rs::{fifty_steps_back_and_forward, a_new_change_drops_the_redo_steps_and_a_new_song_clears_all, undo_can_remove_a_loop_again}; G/loops_panel.rs::helpers_and_undo_through_the_buttons, ctrl_z_and_ctrl_shift_z_undo_and_redo; PT::halve_double_loop_and_loop_n_beats |
| **LOOP-013** AC1 (start delay), AC2 (loop count) | TESTED (engine; CLI `--loop-count`); **GAP (no GUI control, no delay flag, G4)** | ENG/extras.rs::the_loop_count_pauses_exactly_at_b; ENG/audio/extras_tests.rs::start_delay_is_silence_of_its_length_and_a_seek_cancels_it, loop_count_ends_at_b_and_the_delay_does_not_allocate; CLI/render_flags.rs::loop_count_is_a_repeat_and_the_trainer_renders_a_ramp |
| **LOOP-020** AC4 (loop owns settings: pitch and EQ) | TESTED | SE/tests/store.rs::loop_owns_settings_stores_and_restores_pitch_and_eq; CT/mix.rs::open_song_commands_restore_the_session |
| LOOP-020 AC7 (export and import named loops and markers as JSON) | TESTED | CT/drawer.rs::loop_pack_round_trips_through_a_file; SE/portable.rs::loop_pack_round_trip_and_import_is_additive; CLI/batch.rs::session_export_import_round_trips_loops_and_markers |
| **MARK-002** AC3 (loop from marker i to i+1, or between two) | TESTED | CT/drawer.rs::loop_between_markers_either_order_and_to_the_next; G/loops_panel.rs::loop_to_next_marker_makes_the_loop, shift_click_on_two_markers_makes_the_loop; SC4::s9_to_s13_... |
| **TRAIN-001** AC5 (target reached: keep, stop, or ramp again) | TESTED | CT/trainer_ui.rs::at_the_target_the_action_runs_once_and_the_chime_is_a_setting, ramp_again_fires_once_until_the_engine_shows_the_restart; ENG/audio/rt_tests.rs::trainer_steps_land_on_the_wraps_without_allocating |
| **TRAIN-002** AC1 (manual gate) | TESTED | CT/trainer_ui.rs::the_gate_holds_the_speed_until_a_clean_pass_is_confirmed, a_speed_change_by_hand_ends_the_gate, worked_example_through_the_gate; G/trainer_panel.rs::the_manual_gate_holds_the_speed_until_confirmed |
| TRAIN-002 AC2 (settings and reached speed per named loop; resume) | TESTED | CT/trainer_ui.rs::options_round_trip_in_the_session, start_sends_the_ramp_and_stores_it_in_the_loop, best_and_reached_are_stored_and_resume_starts_from_them |
| TRAIN-002 AC3 (personal best shown in the loop list) | TESTED | G/loops_panel.rs::lists_loops_and_markers_with_progress_and_best; G/trainer_panel.rs::best_is_shown_and_the_chime_is_a_stored_setting; CT/drawer.rs::rows_are_in_time_order_with_best_and_progress |
| TRAIN-002 AC4 (chime on reaching the target; setting, default on) | TESTED | CT/trainer_ui.rs::the_chime_command_carries_the_sine, the_chime_is_a_short_fading_sine; ENG/audio/cue_tests.rs (M4-17c `PlayCue`); audible: MANUAL (the owner's listening list) |
| **GUI-001** AC2 (below 900 px: bottom sheet; works to 800x480) | TESTED; GAP (clipped tabs, G12) | CT/shell.rs::narrow_windows_get_a_bottom_sheet; G/panels.rs::side_drawer_is_on_the_right_and_sheet_at_the_bottom, practice_row_fits_at_800, sheet_leaves_practice_controls_and_transport_clickable, snapshot_sheet_{dark,light,high_contrast}; G/mix.rs::panel_is_in_the_bottom_sheet_at_800 |
| GUI-001 AC3 (every menu entry runs its action, shows the shortcut, greys out) | TESTED | CT/menu.rs::{every_entry_is_bound_to_a_key, shortcuts_read_from_the_table, song_and_loop_entries_grey_out, menu_order_is_file_edit_view_playback_help}; G/menu.rs::{menu_titles_are_present_at_both_sizes, menu_entry_runs_the_key_action, song_entries_are_greyed_without_a_song, view_menu_toggles_the_panels}; snapshot_menu_open |
| GUI-001 sidebar and tabbed drawer | TESTED | G/panels.rs::{keys_toggle_sidebar_and_drawer, drawer_has_four_tabs_and_switches, sidebar_lists_the_library_sections, panel_state_is_restored_from_config_and_saved, toggling_panels_keeps_the_click_mapping} |
| **GUI-003** stage mode (hides panels; 2x; targets >= 64 px) | TESTED | CT/stage.rs::{toggle_and_leave, sizes_follow_the_spec, readout_text}; G/stage.rs::{f11_enters_and_esc_leaves_and_the_layout_comes_back, esc_does_not_enter_and_help_keeps_its_esc, every_target_is_at_least_64px, waveform_and_loop_keys_work_in_stage_mode, narrow_window_readout_fits_and_the_waveform_is_tall_enough_with_the_sheet}, snapshot_{dark,light,high_contrast}; SC4::s15_... (F11 on, Esc off). Readable from 2-3 m: MANUAL. Small missing cases: G13 |
| **GUI-010** AC5 [v1] (snap to markers, then zero crossings within 8 px; Ctrl disables) | TESTED | CT/loop_edit.rs::edges_snap_to_markers_then_zero_crossings; CT/mouse.rs (M3 snap tests) |
| GUI-010 AC6 (Shift-click on two markers) | TESTED | G/loops_panel.rs::shift_click_on_two_markers_makes_the_loop |
| **GUI-013** AC4 (drawer lists loops and markers, editable fields, progress, best) | TESTED | G/loops_panel.rs::lists_loops_and_markers_with_progress_and_best, deleting_through_the_drawer_marks_the_session_changed; CT/drawer.rs::typed_times_edit_the_session_and_the_live_loop; snapshot_dark, snapshot_sheet |
| **GUI-014** EQ & Mix panel | TESTED | G/mix.rs::{bypass_buttons_reach_the_engine_and_keep_the_band_values, preset_menu_applies_the_six_builtins, user_slot_stores_and_recalls_through_the_menu, channel_modes_balance_volume_limiter_and_mono, a_band_slider_moves_with_the_keyboard_and_resets_on_double_click, the_meter_shows_...}, snapshot_{dark,light,high_contrast}; SC4::s9_to_s13_... |
| GUI-014 Trainer panel | TESTED | G/trainer_panel.rs::{the_worked_example_runs_through_the_panel, the_manual_gate_holds_the_speed_until_confirmed, best_is_shown_and_the_chime_is_a_stored_setting}; SC4::s9_to_s13_... (Start and Stop through the panel) |
| GUI-014 Export panel (format, range, loop x N, fades, normalise, name, folder, progress, cancel) | TESTED; GAP (rate, Browse, volume, G6) | G/export_panel.rs::{exports_each_format_and_shows_the_suffixed_title, an_existing_file_is_replaced_only_after_a_yes, cancel_leaves_no_file_and_ctrl_e_opens_the_tab}, snapshot_{dark,light}; SC4::s14_... |
| GUI-014 Loops & Markers panel | TESTED | G/loops_panel.rs (all cases above) |
| **GUI-020** `[v1]` rows: Ctrl+Shift+Left/Right halve/double | TESTED | CT/gui_keys.rs::spec_rows; CT/loop_edit.rs (halve, double) |
| GUI-020 Ctrl+Enter (trainer clean pass) | TESTED | G/trainer_panel.rs::the_manual_gate_holds_the_speed_until_confirmed |
| GUI-020 `E` (EQ bypass), `B` (process bypass) | TESTED (were DEFERRED in M3, G7 of M3-ac-audit) | CT/mix.rs::every_gui_binding_plans_its_commands, terminal_has_bypass_and_eq_keys; G/mix.rs::bypass_buttons_reach_the_engine_and_keep_the_band_values |
| GUI-020 F11, Ctrl+B / Ctrl+D, Ctrl+E, Ctrl+Z / Ctrl+Shift+Z | TESTED | G/stage.rs::f11_enters_and_esc_leaves_...; G/panels.rs::keys_toggle_sidebar_and_drawer; G/export_panel.rs::cancel_leaves_no_file_and_ctrl_e_opens_the_tab; G/loops_panel.rs::ctrl_z_and_ctrl_shift_z_undo_and_redo; CT/gui_keys.rs::no_key_is_bound_twice |
| GUI-020 AC4 (all bindings remappable) | M6 | SPEC-INPUT-010 is milestone M6 (owner item 15, "approve defaults") |
| **GUI-030** AC3 (>= 44 px) for the new panels | TESTED | G/panels.rs::tabs_are_at_least_44px_at_both_sizes; G/stage.rs::every_target_is_at_least_64px; snapshots for each panel in dark, light and high contrast |
| **INPUT-001** AC1 (every action reachable in the GUI and the TUI) | TESTED (with the M4-12 and M4-22 actions) | CT/mix.rs::every_gui_binding_plans_its_commands; CT/tui_mix.rs::every_mix_key_is_in_help; CT/key_tests.rs::tui_bindings_are_unchanged; CT/gui_keys.rs::every_row_resolves_to_itself; PT::spec_cli_012_effect_keys_and_status_line. Not reachable in the terminal by key: user preset slots (G9); `export` and `toggle-stage` are window actions (the terminal answers with a message) |
| INPUT-001 AC2, AC3 (impossible action: a message; values clamped) | TESTED | CT/mix.rs::eq_band_steps_snap_clamp_and_stay_optimistic, volume_goes_to_plus_12_and_mutes_below_the_floor; PT::speed_and_pitch_steps_clamp |
| **CLI-004** `[v1]` flags (`--loop-count`, `--eq`, `--eq-preset`, `--preamp`, `--channel`, `--balance`, `--gain`, `--fade-in/out`, `--normalize`) | TESTED | CLI/render_flags.rs::{gain_eq_and_user_presets_change_the_level, channel_swap_and_left_move_the_signal, fades_and_normalize_shape_the_output, loop_count_is_a_repeat_and_the_trainer_renders_a_ramp, play_checks_the_effect_flags_before_opening_a_device}; PT::spec_cli_012_effect_flags_reach_the_view |
| **CLI-010** `[v1]` flags (`--type ogg\|opus\|mp3`, `--repeat`, `--trainer`, `--split-markers`, `--name-template`, `--bitrate`, speed list) | TESTED | CLI/render_flags.rs (all cases above); CLI/session.rs::name_fields_marker_loop_and_n. `--type raw`: DEFERRED (owner item 16) |
| **CLI-012** AC1 (80x24 screen: title, waveform, brackets, ticks, time, speed, pitch, loop, trainer, CPU) | TESTED | PT::screen_80x24_shows_everything, status_line_and_minimal_frame, the_screen_shows_trainer_and_practice_settings, loop_columns_carry_a_background_and_degrade_to_40x10 |
| CLI-012 AC2 (keys follow the GUI map; `q`, `s`, `?`) | TESTED | CT/key_tests.rs::tui_bindings_are_unchanged; PT::keys_markers_and_pedals, keys_drive_the_full_screen_on_the_null_backend, help_overlay_opens_on_question_mark_and_any_key_closes_it, spec_cli_012_effect_keys_and_status_line, saved_loop_and_trainer_keys_are_bound |
| CLI-012 AC3 (one-line prompt for names and times) | TESTED | PT::prompt_names_a_marker_and_cancels, prompt_typed_times_set_a_b_and_go_to, practice_prompt_sends_pre_roll_gap_and_count_in |
| CLI-012 AC4 (session saved on quit unless `--no-session`) | TESTED | PT::quit_saves_the_session_and_no_session_does_not |
| CLI-012 AC5 [v1] (keymap overrides from `[keys]`), `--headless`, `--input-ipc-server` | M6 (G8) | INPUT-010 and INPUT-040 are M6 |
| **CLI-020** `batch` (`-j`, globs, template, exit 8) | TESTED | CLI/batch.rs (all cases above, including batch_usage_errors_exit_2) |

## Stories S9-S19

| story | status | test |
|---|---|---|
| S9 markers, next and previous, loop between markers | TESTED | SC4::s9_to_s13_markers_loops_trainer_eq_and_channel_mode_come_back_on_reopen (three markers, "Loop to next" gives 4-12 s); G/markers.rs::navigation_through_the_planner_and_the_half_second_rule, keys_map_to_marker_actions; G/loops_panel.rs::shift_click_on_two_markers_makes_the_loop |
| S10 named loops with settings, export and import as JSON | TESTED | SC4 (`Ctrl+L` saves, `0` clears, `1` recalls); CT/drawer.rs::loop_pack_round_trips_through_a_file; SE/tests/store.rs::loop_owns_settings_stores_and_restores_pitch_and_eq. The "karaoke settings" part is dropped (owner, item 14) |
| S11 speed trainer through the panel | TESTED | SC4 (Start trainer: speed 60 %, running; Stop trainer); G/trainer_panel.rs; the stepping on the wraps: ENG/audio/rt_tests.rs::trainer_steps_land_on_the_wraps_* (the null backend plays no audio, so the GUI test stops at "started") |
| S12 EQ and presets, no clicks | TESTED (10 bands, accepted: "at least 10"; spec gap F) | SC4 ("Bass boost", restored on reopen); DSP-010..012 rows above |
| S13 channel modes (narrowed: stereo, left, right, mono, swap, invert; no vocal removal) | TESTED | SC4 (`left`, restored on reopen); DSPT/matrix.rs; Vocal cut is an EQ preset (DSP-012 AC1). Narrowing: owner item 14 |
| S14 export whole song or loop, WAV/FLAC/Ogg/Opus/MP3, loop x N | TESTED | SC4::s14_a_loop_times_four_exports_to_flac_and_ogg_with_the_right_length (decoded: 4 x 2 s = 64000 frames, +-8); G/export_panel.rs::exports_each_format_and_shows_the_suffixed_title (FLAC, Ogg, Opus, WAV 24); RT/compressed.rs and RT/mp3.rs |
| S15 playlist with saved settings, auto-advance | TESTED | SC4::s15_a_playlist_auto_advances_and_stage_mode_toggles; G/playlists.rs. Batch export of a playlist from the window ignores the tracks' sessions: G1 |
| S16 pause and count-in between passes | TESTED | CLI/session.rs::render_applies_repeat_pre_roll_gap_and_count_in; RT/looping.rs; ENG/audio/tests.rs::a_loop_start_counts_in_then_plays_the_pre_roll; M2 audit |
| S17 practise with video files (audio track); audio CDs | TESTED (video); DEFERRED (CDs) | DT/trims.rs::video_files_open_with_trimmed_audio (MOV, M4V, MKV, WebM through Symphonia); CDs and HE-AAC/WMA: owner items 4 and 5 ("approve defaults", 2026-11-25). S17's "FFmpeg" wording is spec gap C |
| S19 terminal player (TUI) | TESTED | PT (the key-trace tests, no new case needed): keys_drive_the_full_screen_on_the_null_backend, the_trace_records_keys_actions_and_the_view, keys_markers_and_pedals, screen_80x24_shows_everything, help_lists_one_key_per_row_and_scrolls_when_small, spec_cli_012_effect_keys_and_status_line (EQ, channel, bypass, volume keys), `--no-tui`: CLI/render_flags.rs::play_checks_the_effect_flags_before_opening_a_device. Over SSH = the 80x24 case without a GUI. `--headless`: G8 |
| S18 hands-free (MIDI, pedals, media keys) | M6 | spec gap B |

## Inventory check: `[v1]` rows of `docs/research/t1-a1-feature-inventory.md`

TESTED, DEFERRED (owner) or M6/M7 (owner item 15). Rows whose behaviour is only partly built say so.

| row | status | test / note |
|---|---|---|
| Numeric entry (typed speed, pitch) | TESTED | G/values.rs::typed_speed_syntax, pitch_semitones_and_cents (M3) |
| Pitch toggle `[P]` | TESTED | CT/mix.rs::speed_and_pitch_toggles |
| Speed preset keys | TESTED | CT/mix.rs::speed_and_pitch_toggles; CT/gui_keys.rs::spec_rows |
| Selectable engines (quality modes) | TESTED | crates/engine/tests/audio.rs::playing_streams_positions_and_survives_a_quality_change; G/settings.rs::quality_reaches_the_engine (two modes by ADR 0001; Signalsmith is the second engine) |
| Graphic EQ | TESTED | DSP-010 to DSP-012 rows (10 bands, not 7: spec F) |
| EQ presets (10 slots, a popup menu) | TESTED (GUI); GAP (terminal key and names, G9) | G/mix.rs::user_slot_stores_and_recalls_through_the_menu |
| Karaoke / vocal removal | DEFERRED (owner: dropped; item 14; "Vocal cut" EQ preset and the channel modes remain) | CLAUDE.md "Karaoke/vocal removal was dropped by the owner" |
| Nudge loop | TESTED | M3 audit (GUI-020 AC2, LOOP-003) |
| Double / halve loop | TESTED | CT/loop_edit.rs::halve_and_double_move_b_and_doubling_stops_at_the_song_end |
| Shift loop by its length | TESTED | CT/loop_edit.rs::shift_keeps_the_length_and_stops_at_the_ends |
| Wait between loops (off, N s, equal to the loop length) | TESTED (off, N s); GAP (equal to the loop length, G10) | M2 audit (LOOP-011); RT/looping.rs::a_gap_lengthens_each_pass_by_its_output_time |
| Delay before playback | GAP (G4) | engine only |
| Change speed/pitch at a new loop (trainer) | TESTED | TRAIN-001/002 rows; pitch ramp is `[v2]` (TRAIN-002 AC5) |
| Loop count | TESTED (CLI, engine); GAP (GUI, G4) | see LOOP-013 |
| Presets (saved loops, 10 per song, with a comment) | TESTED | G/slots.rs (M3); loop names; slots 1-9 plus 0 clear (the spec's key set) |
| Reset song parameters | TESTED (window, terminal); GAP (CLI, G2) | CT/mix.rs::reset_song_keeps_loops_and_markers |
| Rewind on stop | GAP (G3) | engine only |
| Waveform display (differentiator) | TESTED | M3 audit (GUI-002) |
| Audio files: AAC/M4A/ALAC/Opus | TESTED | PLAY-001 AC2 row; HE-AAC and WMA DEFERRED (owner item 4) |
| Video files (audio track) | TESTED (Symphonia, no FFmpeg: owner item 4) | DT/trims.rs::video_files_open_with_trimmed_audio |
| Playlists (m3u; `.pls`, `.wpl`, libraries later) | TESTED (m3u, m3u8); DEFERRED (`.pls`, `.wpl`, libraries: owner item 6) | SESS-025 rows |
| Track flow (loop playlist, auto-advance, reset on track change, reorder keys) | TESTED | CT/playlist.rs; G/playlists.rs::the_list_shows_the_tracks_and_reorders_with_keys, hiding_the_sidebar_gives_the_pitch_keys_back |
| Output formats (WAV, MP3, Ogg, FLAC; Opus) | TESTED | EXP-010, EXP-011 rows. WMA, AIFF and CAF output: not in the spec (no AAC either, EXP-011 AC4) |
| Batch "save all songs as WAV" | TESTED (CLI); TESTED (window, tracks' own sessions GAP G1) | CLI/batch.rs; RBG::a_failing_file_does_not_stop_the_batch |
| Save as MP3 shortcut | GAP (G11, propose dropping) | Ctrl+E then MP3 |
| Programmable key commands | M6 | INPUT-010 (owner item 15) |
| Global hotkeys, multimedia keys | M6 | INPUT-041/042 (MPRIS) |
| MIDI remote | M6 | INPUT-020 |
| USB HID pedals | M6 | INPUT-030 |
| Preferences dialog (Controls, Miscellaneous tabs: reverse slider, always on top, zoom) | TESTED (the settings window of M3); M6/M7 (reverse slider, always on top, key tab) | G/settings.rs (M3 audit, GUI-015) |
| Dark mode, HiDPI, multi-monitor, accessibility | TESTED (dark/light/contrast, follows the system); M6/M7 (HiDPI sharpness, screen reader) | G/shell.rs::snapshot_*; theme.rs::system_choice_follows_desktop; GUI-031 is `[v1]` in M6/M7 |

## Frame time with the drawer open (M4-23)

`apps/gui/tests/timings.rs::snappy_timings` (`#[ignore]`, vps, release) now also prints `TIMING frame_ms_1920_drawer_open` (600 frames at 1920 px, EQ tab open). **Not run in this audit**: the vps cannot give a quiet-machine p99 (M3 audit: p99 31 ms under load, mean 2.0 ms), and the owner skipped the M3 p99 check (2026-11-25). Status: **MANUAL / vps** (item M-FT below). `step` excludes GPU submission.

## Manual checklist for the owner (from the M4-23 issue)

Record the result next to each item (device, numbers, date).

- [ ] **M-EQ listen to the six EQ presets** (Flat, Bass boost, Bass cut, Guitar presence, Vocal cut, Bass focus) on real music: each does what its name says, with no clicks while you switch.
- [ ] **M-CH `left`, `right`, `mono` on real music** (S13): each ear gets the expected channel on both ears; `swap` and `invert` behave; the balance control moves the image.
- [ ] **M-BT Bluetooth headset with the limiter at +12 dB** (PLAY-050, DSP-030): raise volume to +12 dB with a loud song and the EQ boosted; no harsh clipping; the clip light lights; the meter moves; set `playhead_offset_ms` until the playhead matches.
- [ ] **M-EX export played in a player on a phone**: loop x4 to FLAC, Ogg, Opus (and MP3 if built with `--features mp3`); the length and the pitch are right, the loop seams are clean, and the tags and the title suffix show.
- [ ] **M-ST stage mode readable from 2-3 m** (GUI-003): speed, pitch and time are readable, all targets are easy to hit; `Esc` and `F11` leave it.
- [ ] **M-TR trainer chime** (TRAIN-002 AC4): the soft chime plays when the target is reached, and the setting turns it off.
- [ ] **M-PL playlist**: drop three songs, auto-advance plays the next track with its own speed and loop; "Batch export playlist..." writes one file per track (the speed comes from the window until G1 is fixed).
- [ ] **M-FT frame time with the drawer open** at 1920 px (p99 < 4 ms). vps run 2026-12-03 (release, lavapipe, no other job): drawer open mean 2.89 / p99 21.9 / max 128 ms; playing without the drawer mean 3.14 / p99 31.7 ms, so the drawer adds no cost and the vps p99 is contention, as in M3. Owner check on a quiet machine: `cargo test --release -p lento-gui --test timings -- --ignored --nocapture` on a quiet machine; read `frame_ms_1920_drawer_open`.
- [ ] **M-TERM terminal player over SSH**: the 80x24 screen, the keys of `?`, a whole practice session.
- [ ] **Exit test S9-S17 and S19** in `lento-gui` and `lento play`, following the story steps in the owner's own words; list what you want changed.
