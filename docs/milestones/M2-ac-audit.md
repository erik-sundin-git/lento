# M2 AC audit (MVP ACs of the M2 requirements, plus non-MVP ACs that M2 implemented)

**Closed 2026-11-14.** Owner decisions at the exit test: saved (named) loops and the trainer are out of `slowdown play` for now, so the TUI parts of LOOP-020 AC2/AC3/AC5/AC6, TRAIN-001 AC1/AC6, CLI-012 AC1 (trainer line) and INPUT-001 AC1 (save/recall/next-prev loop, trainer keys) were DEFERRED (player) at M2 close and are TESTED again in the player since M3-16 (2026-11-14; `<` `>` are now the speed steps, so prev/next saved loop is `;` and `'`); their engine/session tests stand. SPEC-LOOP-001 AC2 was amended (`[` after a loop starts a new loop; tests `set_a_after_the_loop_starts_a_new_loop`, `a_new_loop_after_the_old_one_with_a_downbeat_and_arrows_through_the_player_loop`). The remaining PARTIAL rows go to the backlog (owner closed M2 with them open).

Paths: CLI = apps/cli/tests/cli.rs; CS = apps/cli/tests/session.rs; PT = apps/cli/src/play/tests.rs (headless player on the silent engine); PR = apps/cli/src/practice.rs; LR = crates/dsp/tests/loop_reader.rs; GAP = crates/dsp/tests/gap.rs; RL = crates/render/tests/looping.rs; RT = crates/render/tests/render.rs; ENGC = crates/engine/src/control.rs; ENGA = crates/engine/src/audio/tests.rs; ENGR = crates/engine/src/audio/rt_tests.rs; ENGX = crates/engine/src/audio/transitions_audio.rs; ENGT = crates/engine/tests/; OPS = crates/session/src/ops.rs; RST = crates/session/src/restore.rs; AUTO = crates/session/src/autosave.rs; ID = crates/session/src/identity.rs; SES = crates/session/tests/store.rs; TL = crates/types/src/loops.rs; TT = crates/types/src/tempo.rs; DC = crates/decode/tests/channels.rs.

Rows marked "(M1)" were audited in `M1-ac-audit.md` and are repeated only where M2 changed the status. `#[ignore]`d spec-length runs (LR::no_seam_clicks_spec_length, LR::beat_and_pass_length_spec_length) are run by the orchestrator on the vps; the default runs use fewer wraps (10 and 9 passes).

M2-14/15/16 (updated by the orchestrator 2026-11-14) added the practice and trainer controls, the loop and marker keys and the session gap unit; the tests named below were read and assert the AC. New tests: PT::trainer_keys_start_stop_and_need_a_loop, trainer_settings_prompt_and_bad_input, practice_prompt_sends_pre_roll_gap_and_count_in, count_in_key_toggles_and_remembers, beats_per_loop_gives_the_engine_a_beat_without_a_grid, practice_flags_override_the_session_and_bad_spans_are_usage, the_screen_shows_trainer_and_practice_settings, save_loop_recall_slots_and_step_through_loops, tab_selects_and_arrows_nudge_with_the_spec_steps, with_a_grid_a_nudge_moves_one_snap_unit_and_the_downbeat_uses_ms_steps, halve_double_loop_and_loop_n_beats, bpm_halve_double_and_clear_grid, markers_are_renamed_moved_and_deleted_at_the_playhead, a_saved_loop_survives_a_reopen_and_recalls_by_slot; PR::spec_loop_012_ac2_the_grid_wins_over_beats_per_loop; OPS::next_and_previous_loop_follow_time_order_and_wrap; SES::gap_unit_round_trips_and_old_files_load_as_seconds.

M2-11 added: PT::m2_11_end_to_end_scenario_is_restored_on_reopen (open, grid, loop, named beat-timed loop, marker, practice settings, trainer 60 to 80 %, quit, reopen on a copy of the same store), SES::spec_sess_010_ac2_every_field_round_trips, PT::spec_loop_030_ac5_speed_and_pitch_never_change_the_grid.

| AC | status | test / note |
|---|---|---|
| CLI-002 `--session`, `--no-session` | TESTED | CS::spec_cli_002_session_key_and_file, spec_cli_002_no_session_never_touches_the_store; PT::quit_saves_the_session_and_no_session_does_not |
| CLI-002 `-v` | PARTIAL | parsed only, no extra output exists (M1) |
| CLI-002 `--quality`, `--json`, `--config`, `-q` | TESTED | (M1) CLI::out_of_range_values..., explicit_config_file_warns..., render_json_progress_events |
| CLI-004 flags `--loop`, `--pre-roll`, `--gap`, `--count-in`, `--beats-per-loop`, `--bpm`, `--downbeat`, `--beats-per-bar`, `--snap` | TESTED (render); PARTIAL (play) | render: PR::spans_in_seconds_beats_and_bars, loop_forms_and_grid_errors, snap_flag_snaps_the_loop_and_flags_override_the_session, saved_loops_and_markers_resolve_by_name; CS::loop_and_grid_flag_errors_exit_2, bypass_comes_from_the_session_and_beats_per_loop_on_a_range_warns, render_applies_repeat_pre_roll_gap_and_count_in. `play` (M2-14): `--pre-roll --gap --count-in --beats-per-loop` and `--trainer*` are accepted and override the session (PT::practice_flags_override_the_session_and_bad_spans_are_usage); `play` still refuses `--loop`, `--bpm`, `--downbeat`, `--beats-per-bar`, `--snap` (set them with the keys) |
| CLI-004 `--range`, `--from/--to/--ss`, `--speed`, `--pitch`, `--bypass` | TESTED | (M1) CLI::flags_accepts_processing_aliases_and_hyphen_pitch; CS::bypass_comes_from_the_session... |
| CLI-004 AC1 | TESTED | CS::spec_cli_004_ac1_save_round_trip_and_precedence (flag overrides the session for one run, `--save` writes) |
| CLI-010 AC1, AC3, AC4 | TESTED | (M1) |
| CLI-010 AC2 | NOT IMPLEMENTED | stdin input is in the backlog (owner 2026-11-11) |
| CLI-010 AC5 | TESTED | CLI::spec_cli_010_ac5_dry_run_prints_settings_and_names_without_rendering |
| CLI-010 flags `--save` | TESTED | CS::spec_cli_004_ac1_save_round_trip_and_precedence |
| CLI-010 flag `--rate` | NOT IMPLEMENTED | backlog (EXP-010 AC4) |
| CLI-011 AC1 | PARTIAL | CS::spec_cli_011_ac1_info_reports_session_status_with_counts (stored, loops, markers); bit depth still null (backlog) |
| CLI-011 AC2 | TESTED | (M1) CLI::info_json_for_generated_fixture |
| CLI-012 flags `--start`, `--paused`, `--no-tui`, `--device` | TESTED | PT::start_overrides_the_end_of_song_rule, device_errors_exit_6, status_line_and_minimal_frame. M2-14 adds `--trainer` and the practice flags (CLI-004 row) |
| CLI-012 AC1 | PARTIAL | PT::screen_80x24_shows_everything (title, waveform, A/B, markers, time, speed, pitch, loop); trainer progress and practice settings: PT::m2_11_end_to_end_scenario_is_restored_on_reopen (`trainer 60.0%  pass 1/2`), the_screen_shows_trainer_and_practice_settings. Still missing: the CPU readout is the literal `cpu --` (needs engine API; backlog) |
| CLI-012 AC2 | PARTIAL | PT::keys_markers_and_pedals, help_overlay_opens_on_question_mark..., keys_drive_the_full_screen_on_the_null_backend, plus the M2-14/15 key tests (trainer, count-in, save/recall/next/prev loop, nudge, halve/double, grid, marker edit). Still no key for bypass, volume or EQ (`b`/`e` reserved; EQ is v1) |
| CLI-012 AC3 | TESTED | PT::prompt_names_a_marker_and_cancels, prompt_typed_times_set_a_b_and_go_to, prompt_line_shows_in_the_status_line_and_the_frame |
| CLI-012 AC4 | TESTED | PT::quit_saves_the_session_and_no_session_does_not |
| CLI-013 `show`, `set` | TESTED | CS::spec_cli_013_session_set_and_show_snapshots |
| CLI-013 `path`, `reset`, `markers`, `loops` | NOT IMPLEMENTED | `SessionCmd` has only `show` and `set` (apps/cli/src/args.rs): Gaps 3 |
| CLI-013 AC1 | TESTED | CS::spec_cli_013_ac1_set_rejects_unknown_keys_and_bad_values_with_exit_2 |
| EXP-003 AC1 | TESTED | (M1) RT::spec_exp_003_bypass_and_limiter |
| EXP-003 AC2 | TESTED | RL::passes_without_extras_are_exactly_the_loop (loop, pre-roll, gap and count-in appear only in loop export); CS::render_applies_repeat_pre_roll_gap_and_count_in |
| EXP-003 AC3 | TESTED | RT::spec_exp_003_ac3_mono_song_exports_as_mono_stereo_stays_stereo |
| EXP-010 AC1, AC3, AC5 | TESTED | (M1) RT::spec_exp_010_wav_depths_and_dither, spec_exp_010_format_from_extension |
| EXP-010 AC2 | PARTIAL | FLAC 16/24 tested (RT::spec_exp_010_flac_round_trip_matches_wav); level 5 not selectable (backlog) |
| EXP-010 AC4 | NOT IMPLEMENTED | backlog |
| EXP-012 AC1 | PARTIAL | RT::spec_exp_012_tags; track number backlog |
| EXP-012 AC2, AC3 | TESTED | (M1) RT::spec_exp_012_tags, bypass_hides_speed_and_pitch_in_title_and_name |
| EXP-021 AC1 (v1, in M2) | TESTED | RL::passes_without_extras_are_exactly_the_loop; CS::render_applies_repeat_pre_roll_gap_and_count_in (`--repeat`) |
| EXP-021 AC2 (v1, in M2) | TESTED | RL::pre_roll_starts_before_a_and_every_pass_adds_to_each, a_gap_lengthens_each_pass_by_its_output_time, the_count_in_ends_one_beat_before_a; CS::render_applies_the_sessions_every_pass |
| EXP-021 AC3 (v1, in M2) | TESTED | RL (all length tests, at several speeds); count-in is nominal + 0 to the onset bias (owner 2026-11-14), see crates/render/tests/looping.rs::the_count_in_keeps_time_at_other_speeds. Spec text still says exact: amend later |
| EXP-021 AC4 (v1) | NOT IMPLEMENTED | `--trainer` export is v1, not in M2 |
| EXP-031 AC1 | TESTED | RT::spec_exp_031_name_template; CS::name_fields_marker_loop_and_n (`{marker}`, `{loop}`, `{n}`) |
| EXP-031 AC2, AC3, AC4 | TESTED | (M1) RT::spec_exp_031_overwrite_and_input_rules; CLI::sigint_cancels_with_130_and_leaves_no_files |
| INPUT-001 AC1 | PARTIAL | M2-14/15 added select-point (Tab), nudge, save-loop, recall-loop, next/prev-loop, halve/double-loop, toggle-count-in, trainer-toggle (PT::save_loop_recall_slots_and_step_through_loops, tab_selects_and_arrows_nudge_with_the_spec_steps, halve_double_loop_and_loop_n_beats, count_in_key_toggles_and_remembers, trainer_keys_start_stop_and_need_a_loop). Still missing in the TUI: trainer-clean-pass, toggle-bypass, volume, EQ (EQ is v1) |
| INPUT-001 AC2 | PARTIAL | PT::snap_needs_a_grid_and_a_loop_keeps_one_unit (message, no error); no sweep over every action in an impossible state |
| INPUT-001 AC3 | TESTED | PT::speed_and_pitch_steps_clamp, prompt_typed_times_set_a_b_and_go_to (clamping) |
| INPUT-011 | TESTED | PT::keys_markers_and_pedals (PageDown toggle, PageUp last start); manual pedal check is the owner's |
| LOOP-001 AC1 | TESTED | PT::a_and_b_set_the_loop (key at the playhead), prompt_typed_times_set_a_b_and_go_to (typed); drag is GUI |
| LOOP-001 AC2, AC3 | TESTED | TL::swaps_so_a_before_b, short_loop_extends_at_b_or_moves_a_at_end |
| LOOP-001 AC4, AC6 | TESTED | PT::a_and_b_set_the_loop (toggle keeps A/B, setting both turns looping on, clear removes) |
| LOOP-001 AC5 | TESTED | ENGC::loop_passes_and_play_from_a; ENGA::seeks_inside_and_outside_a_loop, loop_positions_and_wraps; LR::changes_apply_at_the_next_wrap... (a loop behind a non-looping playhead is not entered) |
| LOOP-002 AC1 | TESTED | LR (equal-power gain helper, 10 ms, quarter-loop cut in changes_apply_at_the_next_wrap...), GAP::fades_follow_the_crossfade_and_a_plays_at_full_level (5 and 20 ms) |
| LOOP-002 AC2 | TESTED | LR::no_seam_clicks_on_a_tone_at_50_100_150 (10 wraps, 0.4 s loop), no_seam_clicks_with_pre_roll_every_pass. The spec length (100 wraps, 2 s) is LR::no_seam_clicks_spec_length, `#[ignore]`, run on the vps. Live path through the engine: ENGR::the_wrap_frame_is_known_inside_the_crossfade. **Spec length run on the vps 2026-11-14 (release, `--ignored`): passed.** |
| LOOP-002 AC3 | TESTED | LR::the_stretcher_is_never_reset_on_a_wrap; trainer wraps keep the stretcher too (ENGR::trainer_steps_land_on_the_wraps_without_allocating) |
| LOOP-002 AC4 | PARTIAL | LR::beat_and_pass_length_hold_across_the_wrap (9 passes, relative rule below 100 % per the 2026-11-12 decision); ENGR::trainer_steps_land_on_the_wraps_with_a_gap; RL::passes_without_extras_are_exactly_the_loop (render). Spec-length: LR::beat_and_pass_length_spec_length, `#[ignore]`, vps |
| LOOP-002 AC5 | TESTED | ENGC::loop_passes_and_play_from_a (pass 1-based, restarts after a seek/PlayFromA); ENGA::wraps_from_before_a_seek_are_not_reported |
| LOOP-003 AC1-AC3 | TESTED | TL::nudges_respect_limits_and_keep_length, nudges_never_panic_on_degenerate_loops; TUI: PT::tab_selects_and_arrows_nudge_with_the_spec_steps (10 ms, Shift 100 ms, Ctrl 1 ms; A, B, whole loop keeps its length; A stops at 0). The steps are fixed, not settings |
| LOOP-003 AC4 | TESTED | LR::changes_apply_at_the_next_wrap_and_a_b_behind_wraps_at_once; ENGA::loop_changes_while_playing |
| LOOP-010 AC1 | TESTED | ENGC::pre_roll_gap_and_count_in_commands (0-10 s clamp); LR::fade_into_silence_at_the_song_end_and_before_the_song_start (limited by the song start); TUI: PT::practice_prompt_sends_pre_roll_gap_and_count_in (typed seconds, 10 s clamp; no 0.1 s step key) |
| LOOP-010 AC2 | TESTED | LR::pre_roll_starts_the_first_pass_or_every_pass_before_a; ENGA::a_loop_start_counts_in_then_plays_the_pre_roll; ENGR::pre_roll_first_pass_and_every_pass; ENGC::loop_passes_and_play_from_a (play-from-A, trainer start) |
| LOOP-010 AC3 | PARTIAL | pre-roll does not wrap, so it is not a pass (ENGR::pre_roll_first_pass_and_every_pass); the pre-roll region is not drawn in the TUI |
| LOOP-011 AC1 | TESTED | ENGC::pre_roll_gap_and_count_in_commands (0-10 s); GAP::the_gap_is_silence_in_output_time_between_fades |
| LOOP-011 AC2 | TESTED | GAP::fades_follow_the_crossfade_and_a_plays_at_full_level, no_clicks_at_the_gap_edges_and_chunking_never_changes_the_output |
| LOOP-011 AC3 | TESTED | GAP::the_gap_is_silence_in_output_time..., beats_keep_time_across_the_gap; ENGR::a_gap_lengthens_each_pass_by_its_output_time. A gap in beats is stored as beats since M2-16 (SES::gap_unit_round_trips_and_old_files_load_as_seconds; PT::beats_per_loop_gives_the_engine_a_beat_without_a_grid restores `Gap::Beats`) |
| LOOP-012 AC1 | PARTIAL | beat count 0-8 clamped (ENGC::pre_roll_gap_and_count_in_commands, GAP::count_in_ends_one_beat_before_a, PT::practice_prompt_sends_pre_roll_gap_and_count_in); "default 4 when on" and the toggle: PT::count_in_key_toggles_and_remembers. The accent (1760 vs 880 Hz, gap.rs `CLICK_HZ`) is not asserted (Gaps 5) |
| LOOP-012 AC2 | TESTED | grid form: GAP::count_in_ends_one_beat_before_a, ENGR::the_count_in_ends_one_beat_before_a, RL::the_count_in_keeps_time_at_other_speeds. Beats per loop without a grid: render (CS::bypass_comes_from_the_session_and_beats_per_loop_on_a_range_warns, RL) and live (PT::beats_per_loop_gives_the_engine_a_beat_without_a_grid: engine-only `SetTempoGrid`, beat = loop / N, downbeat A). The grid wins when both exist: PR::spec_loop_012_ac2_the_grid_wins_over_beats_per_loop |
| LOOP-012 AC3 | PARTIAL | at loop start and every pass: GAP::count_in_ends_one_beat_before_a, a_count_in_inside_the_pre_roll_is_not_dropped, ENGA::a_loop_start_counts_in_then_plays_the_pre_roll; "a gap shorter than the count-in is lengthened" is only implied by the click counts in GAP (`3 * g + 4` onsets) |
| LOOP-012 AC4 | PARTIAL | clicks are generated in the gap stage after the stretcher (no pitch/EQ by construction); no test with pitch shifted and EQ on (EQ is v1); volume and limiter order covered by chain tests (M1) |
| LOOP-012 AC5 | TESTED | GAP::count_in_ends_one_beat_before_a, a_count_in_after_a_seek_lands_one_beat_before_a; RL::the_count_in_ends_one_beat_before_a (to the audible onset, owner decision 2026-11-13, 50/100/150 %) |
| LOOP-020 AC1 | TESTED | OPS::save_default_name_slots_and_flags (default name: marker at or before A, else "Loop N") |
| LOOP-020 AC2 | TESTED | OPS::save_default_name_slots_and_flags, slot_collision_and_overflow (slots 1-9); TUI `S`/Ctrl+L save and `1`-`9` recall: PT::save_loop_recall_slots_and_step_through_loops, a_saved_loop_survives_a_reopen_and_recalls_by_slot |
| LOOP-020 AC3 | TESTED | OPS (recall returns region, speed, pre-roll); PT::save_loop_recall_slots_and_step_through_loops (looping on, stored speed sent, seek to A when paused, PlayFromA when playing); PT::a_restored_named_loop_stays_named...; CLI `--loop @name` (PR::saved_loops_and_markers_resolve_by_name) |
| LOOP-020 AC4 | TESTED | OPS::save_default_name_slots_and_flags (stored speed); PT::m2_11_end_to_end_scenario_is_restored_on_reopen (60 % comes back) |
| LOOP-020 AC5 | TESTED | OPS::rename_delete_clear (rename, delete); TUI `W`/`X`: PT::rename_and_delete_the_active_saved_loop (M3-16); PT::a_restored_named_loop_stays_named_and_a_stored_temp_loop_survives (editing a recalled loop changes the temporary loop only); no "update loop" action (backlog) |
| LOOP-020 AC6 | TESTED | OPS::next_and_previous_loop_follow_time_order_and_wrap (`step_loop`); TUI `;` `'` (M3-16; was `<` `>`): PT::save_loop_recall_slots_and_step_through_loops |
| LOOP-030 AC1 | TESTED | TT::beat_conversion_round_trips_for_any_integer, grid_is_clamped, bars_of_three_and_negative_beats |
| LOOP-030 AC2 | TESTED | TT::tap_tempo_median_gap_and_speed; PT::tap_tempo_converts_by_speed_and_downbeat_follows_the_playhead (4 taps, during playback, 2 s pause); typed: PT::typed_bpm_is_saved_with_the_session_and_shown |
| LOOP-030 AC3 | TESTED | set downbeat: PT::tap_tempo_converts_by_speed...; nudge downbeat (Tab to downbeat, ms steps), halve/double BPM (`(` `)`): PT::with_a_grid_a_nudge_moves_one_snap_unit_and_the_downbeat_uses_ms_steps, bpm_halve_double_and_clear_grid |
| LOOP-030 AC4 | TESTED | stored: PT::typed_bpm_is_saved_with_the_session_and_shown, OPS::tempo_grid_round_trip_keeps_extra, RST; with no grid the loop is plain: PT::snap_needs_a_grid...; clear (`D`, session and engine): PT::bpm_halve_double_and_clear_grid |
| LOOP-030 AC5 | TESTED | PT::spec_loop_030_ac5_speed_and_pitch_never_change_the_grid (added in M2-11); the grid is in source time by type |
| LOOP-031 AC1 | TESTED | TT::snaps_to_nearest_beat_and_bar; PT::snap_applies_to_set_a_and_b_but_not_typed_times (typed not snapped, snap off) |
| LOOP-031 AC2 | TESTED | TT::snap_loop_whole_units_and_same_line, loop_n_units_from_a, loop_from_warns_outside_1_to_64; PT::snap_needs_a_grid_and_a_loop_keeps_one_unit; CLI `--beats-per-loop` (PR); TUI `N` (loop N beats from A, or from the playhead), `h`/`H`: PT::halve_double_loop_and_loop_n_beats |
| LOOP-031 AC3 | TESTED | TT::unit_nudges_and_limits; TUI: PT::with_a_grid_a_nudge_moves_one_snap_unit_and_the_downbeat_uses_ms_steps (one beat per arrow with a grid) |
| LOOP-031 AC4 | TESTED | LR::beat_and_pass_length_hold_across_the_wrap (150 %, 100 %, 50 % relative rule; 9 passes); ENGR::trainer_steps_land_on_100_wraps, trainer_steps_from_and_to_100_percent_are_in_time (trainer changing speed at the wrap, ±2 ms). Spec length: LR::beat_and_pass_length_spec_length, `#[ignore]`, vps. **Spec length run on the vps 2026-11-14 (release, `--ignored`): passed.** |
| LOOP-031 AC5 | TESTED | OPS::beat_timed_loop_keeps_exact_ab_when_grid_changes; PT::m2_11_end_to_end_scenario_is_restored_on_reopen (beat_timed flag survives) |
| LOOP-032 AC1 | PARTIAL | flag forms: PR::spans_in_seconds_beats_and_bars, PT::practice_flags_override_the_session_and_bad_spans_are_usage; engine/render: GAP::beats_keep_time_across_the_gap, ENGC::pre_roll_gap_and_count_in_commands; TUI gap in beats: PT::practice_prompt_sends_pre_roll_gap_and_count_in; stored as beats (M2-16). Pre-roll in beats is not offered (seconds only, live and session) |
| LOOP-032 AC2 | PARTIAL | grid-length beat and the beats-per-loop fallback: see LOOP-012 AC2 (TESTED); "a count-in in a beat-timed gap fills the last beats of the gap": GAP click counts only |
| LOOP-032 AC3 | PARTIAL | GAP::beats_keep_time_across_the_gap (gap in beats, ±2 ms), ENGR::trainer_steps_land_on_the_wraps_with_a_gap; pre-roll in beats has no timing test |
| MARK-001 AC1 | TESTED | PT::keys_markers_and_pedals (`m`, also playing); OPS::markers_sorted_clamped_labelled (default "Marker N") |
| MARK-001 AC2 | TESTED | OPS::markers_sorted_clamped_labelled, colours |
| MARK-001 AC3 | TESTED | OPS::markers_sorted_clamped_labelled (rename, move, delete, two within 1 ms); PT::prompt_names_a_marker_and_cancels (name at add time); TUI `w`/`v`/`x` on the nearest marker: PT::markers_are_renamed_moved_and_deleted_at_the_playhead |
| MARK-002 AC1 | TESTED | OPS::navigation (0.5 s rule); PT::keys_markers_and_pedals |
| MARK-002 AC2 | TESTED | OPS::navigation (`marker_number`); PT::keys_markers_and_pedals (Alt+digit) |
| PLAY-001 AC6 | TESTED | DC::mono_stays_one_channel, five_one_front_left_right_and_centre, five_one_lfe_and_surrounds_are_dropped; ENGR::mono_is_mapped_to_both_output_channels (M2-12; was UNTESTED in M1) |
| PLAY-011 AC1 | PARTIAL | absolute seek: ENGA::seek_positions_within_1_ms; typed: PT::prompt_typed_times_set_a_b_and_go_to; relative ±2/±10 s are keys (PT::keys_markers_and_pedals) |
| PLAY-011 AC2 | TESTED | ENGX::spec_play_011_ac2_seek_during_playback_leaves_at_most_50_ms (was UNTESTED in M1) |
| PLAY-011 AC3 | TESTED | ENGC::loop_passes_and_play_from_a (PlayFromLastStart), PT::keys_markers_and_pedals (PageUp/Enter); was NOT IMPLEMENTED in M1 |
| PLAY-011 AC4 | TESTED | (M1) ENGT::transitions::seek_clamps_and_pause_keeps_the_playhead |
| PLAY-012 AC1 | PARTIAL | (M1) position within 1 ms on the null backend; ENGR::stamp_follows_the_heard_frame_through_a_seek; loopback is manual |
| PLAY-012 AC2 | NOT IMPLEMENTED | backlog (owner 2026-11-11) |
| PLAY-020 AC1, AC2, AC4 | TESTED | (M1) types speed.rs, dsp stretch.rs; PT::speed_and_pitch_steps_clamp (±5, ±1, reset) |
| PLAY-020 AC3 | TESTED | ENGX::spec_play_020_ac3_a_speed_change_is_audible_within_250_ms (was PARTIAL in M1) |
| PLAY-020 AC5 | DEFERRED | GUI slider (M3) |
| PLAY-040 AC1 | TESTED | (M1) crates/dsp/tests/switch.rs; ENGT::audio::playing_streams_positions_and_survives_a_quality_change |
| PLAY-040 AC2 | NOT IMPLEMENTED | backlog (MAY) |
| PLAY-040 AC3 | DEFERRED | manual listening |
| SESS-001 AC1 | TESTED | CS::spec_cli_002_session_key_and_file; SES::fresh_save_load_round_trip (`<dir>/ab/abcdef.json`) |
| SESS-001 AC2, AC3 | TESTED | ID::copies_share_and_move_keeps_session, fast_id_* |
| SESS-001 AC4 | TESTED | ID::edited_file_offers_relink; CS::spec_sess_001_ac4_changed_file_warns_and_relinks_only_with_the_flag |
| SESS-001 AC5 | TESTED | SES::env_override_and_bad_keys; crates/config/tests/layering.rs (CLI-030 AC2) |
| SESS-003 AC1 | PARTIAL | SES::leftover_temp_does_not_corrupt_and_is_replaced, unique_temp_names_and_stale_cleanup (temp file + rename); no kill-during-write test |
| SESS-003 AC2 | TESTED | SES::corrupt_file_is_renamed_aside_with_timestamp; PT::read_only_session_is_a_message_not_a_failure |
| SESS-003 AC3 | TESTED | SES::unknown_fields_round_trip; OPS::json_round_trip_after_ops_keeps_unknown_fields |
| SESS-003 AC4 | TESTED | SES::newer_version_is_read_only_and_never_overwritten; CS::session_set_on_a_newer_version_session_fails_with_exit_5_and_changes_nothing |
| SESS-010 AC1 | PARTIAL | times are seconds by construction (OPS, RST); no test grep for a sample-count field. Stored fields: all listed MVP fields exist in `Session` (identity, playback, loops, markers, practice, tempo, trainer, position, start point). Quality mode stored; volume stored |
| SESS-010 AC2 | TESTED | SES::spec_sess_010_ac2_every_field_round_trips (added in M2-11, all fields, 1 µs); PT::m2_11_end_to_end_scenario_is_restored_on_reopen (through the player and a copied store) |
| SESS-010 AC3 | PARTIAL | restore works in source seconds (RST::spec_sess_020_ac1_restores_stored_state); no test opens at two device rates (the session holds no device rate, so it holds by construction) |
| SESS-011 | TESTED | crates/config/tests/layering.rs; the session model has no device, theme or key-binding fields (SES::partial_sections_get_neutral_defaults) |
| SESS-020 AC1 | TESTED | RST::spec_sess_020_ac1_restores_stored_state; PT::spec_sess_020_ac1_open_restores_loop_position_and_grid_on_the_engine; practice and trainer settings come back into the player: PT::m2_11_end_to_end_scenario_is_restored_on_reopen. The reopen sends them to the engine (`play/mod.rs` start-up, `practice_commands`) but no test reads them back from the engine. The trainer itself does not auto-start on reopen (only `--trainer`; deferred in the M2-14 notes) |
| SESS-020 AC2 | TESTED | RST::spec_sess_020_ac2_defaults_without_a_session |
| SESS-020 AC3 | TESTED | PT::spec_sess_020_ac3_no_session_restores_nothing_and_writes_nothing; CS::spec_cli_002_no_session_never_touches_the_store |
| SESS-020 AC4 | TESTED | RST::spec_sess_020_ac4_out_of_range_is_clamped_with_warnings; PT::spec_sess_020_ac4_a_loop_beyond_the_file_is_clamped_with_a_warning |
| SESS-021 AC1 | TESTED | AUTO::spec_sess_021_ac1_saves_after_a_quiet_period_no_later_than_2s (1 s quiet, 5 s max wait; "at most 2 s after the last change" holds for a single change, a continuous burst saves at 5 s); PT::spec_sess_021_ac1_autosave_follows_the_injected_clock; on exit: PT::quit_saves_the_session... |
| SESS-021 AC2 | TESTED | CS::spec_cli_002_no_session_never_touches_the_store, spec_cli_011_read_only_commands_leave_a_corrupt_session_untouched, spec_cli_004_ac1_save_round_trip_and_precedence (no write without `--save`) |
| SESS-021 AC3 | TESTED | PT::spec_sess_021_ac3_a_song_only_opened_gets_a_session_with_its_position |
| SESS-021 AC4 | PARTIAL | `q` writes at once (PT::quit_saves_the_session_and_no_session_does_not); `plan` maps `s` to `save: true` the same way (actions.rs) but no test presses `s` |
| SESS-022 AC1 | TESTED | PT::spec_sess_022_ac1_a_named_loop_saved_elsewhere_survives_play_and_resolves (resolves through `--loop @name` code, PR::saved_loops_and_markers_resolve_by_name). No GUI yet: the other direction is by construction (same crate) |
| SESS-023 AC1 | TESTED | ID::recent_order_limit_missing_clear (max 20, newest first); PT::spec_sess_021_ac3_... (play records the song) |
| SESS-023 AC2 | PARTIAL | missing flag and remove: ID::recent_order_limit_missing_clear; greying and "locate" are GUI |
| SESS-023 AC3 | PARTIAL | `Store::clear_recent` tested (ID); no CLI command exposes it |
| TRAIN-001 AC1 | TESTED | ENGC::trainer_steps_every_n_passes_to_the_target, api.rs::trainer_settings_step_towards_the_target (range clamps, defaults); TUI: PT::trainer_settings_prompt_and_bad_input (`t` prompt, clamps, bad input changes nothing), trainer_keys_start_stop_and_need_a_loop; flags: PT::practice_flags_override_the_session_and_bad_spans_are_usage |
| TRAIN-001 AC2 | TESTED | ENGC::trainer_steps_every_n_passes_to_the_target (start speed, looping on, plays from A); PT::m2_11_end_to_end_scenario_is_restored_on_reopen (StartTrainer 60 % reaches the engine) |
| TRAIN-001 AC3 | TESTED | ENGC::trainer_steps_every_n_passes_to_the_target; ENGR::trainer_steps_land_on_the_wraps_without_allocating, trainer_steps_land_on_the_wraps_with_pitch, trainer_steps_land_on_100_wraps (step exactly at the wrap) |
| TRAIN-001 AC4 | TESTED | ENGC::trainer_steps_every_n_passes_to_the_target (80 down to 70 by 4: 76, 72, 70) |
| TRAIN-001 AC5 | TESTED | ENGC::trainer_steps_every_n_passes_to_the_target (keeps looping at 70 %) |
| TRAIN-001 AC6 | TESTED | `Event::Trainer` carries speed, pass_in_step, progress (ENGC test); shown in the TUI: PT::m2_11_end_to_end_scenario_is_restored_on_reopen (`trainer 60.0%  pass 1/2`) |
| TRAIN-001 AC7 | TESTED | ENGC::trainer_steps_every_n_passes_to_the_target (SetSpeed stops it and keeps the speed); ENGA::stopping_the_trainer_keeps_a_rendered_step, an_explicit_speed_with_the_stop_drops_a_rendered_step |
| TRAIN-001 AC8 | TESTED | ENGC::trainer_steps_every_n_passes_to_the_target ("AC8" 60/70/5/2: 600,650,650,700,...) |

## End-to-end scenario (M2-11)

PT::m2_11_end_to_end_scenario_is_restored_on_reopen drives the real player loop on the silent engine: a generated WAV, `P120` (grid), typed A=2 s and B=6 s (a 4 s loop on beats), a marker, quit (autosave to a temp store). The test then adds what a frontend stores beyond the keys (a beat-timed named loop "chorus" at 60 %, pre-roll 1.5 s, gap 2 s, count-in 4, trainer 60 to 80 % by 10 every 2 passes), starts the trainer on the engine (speed goes to 60 %), saves, and reopens on a copy of the store: loop and looping, grid, the named loop with its flag and speed, the marker, the practice settings and the trainer settings all come back. No wall clock beyond the 3 s `wait_for` bound the other player tests use; no sound card. The trainer stepping itself needs wraps, which a silent engine does not produce, so it stays covered by the manual-clock engine tests above. Since M2-14 the test sets the practice and trainer settings with the keys (`t`, `c`, `T`), checks the trainer progress line, and finds the settings in the reopened player; only the beat-timed named loop is still written by the test.

No bugs found.

## Gaps (ranked)

1. ~~**`play` cannot use the practice features or the trainer**~~: done in M2-14 (keys, flags, progress line, restore). Left: the CPU readout (`cpu --`), trainer auto-start on reopen, pre-roll in beats. Original note: No trainer, count-in, gap or pre-roll key or flag; `play` refuses `--loop`, `--pre-roll`, `--gap`, `--count-in`, `--bpm` and the rest; `restore` does not send `SetPreRoll`/`SetGap`/`SetCountIn`/`StartTrainer` from the session; no trainer progress line, CPU readout shows `cpu --`. Action (b), needs code: a follow-up issue "M2-14 play: practice settings, trainer keys and progress" (about 300-400 lines, Sonnet, no engine API change). Needs the owner's decision whether it belongs in M2.
2. ~~**Loop keys missing in the TUI**~~: done in M2-15 (incl. `step_loop` in session). Left: rename/delete a named loop from the TUI (LOOP-020 AC5); bypass, volume and trainer-clean-pass keys (INPUT-001 AC1). Original note: **Loop keys missing in the TUI** (INPUT-001 AC1, LOOP-003, LOOP-020 AC2/AC3/AC6, LOOP-030 AC3, LOOP-031 AC2/AC3, MARK-001 AC3): save-loop, recall slot 1-9, next/prev loop, nudge, halve/double, loop N beats, nudge downbeat, clear grid, rename/move/delete marker. The types and session ops exist. Action (b), about 250 lines (can share issue 1 or be a second one). The next/prev named-loop op (LOOP-020 AC6) is also missing in the session crate (about 30 lines).
3. **Deferred to the backlog (owner 2026-11-14):** **`session path|reset|markers|loops` subcommands** (CLI-013) and a CLI way to clear the recent list (SESS-023 AC3). Action (b), about 200 lines; or (c) defer with the owner's OK, since `show`/`set` cover the exit test.
4. ~~Spec-length runs~~: done, both `#[ignore]`d loop_reader runs passed on the vps on 2026-11-14 (145 s, release); LOOP-002 AC2 and LOOP-031 AC4 are TESTED. LOOP-002 AC4 stays PARTIAL as listed above.
5. **LOOP-012 AC1 accent and AC4 (pitch-independent clicks)** have no assertion. Action (a), about 30 lines in crates/dsp/tests/gap.rs (measure the two click frequencies; shift pitch, repeat). Not done here: needs a Chain set-up outside the 30-line budget.
6. **SESS-003 AC1 kill-during-write** only by construction. Action (c): defer; atomic rename is covered.
7. **Backlog carried (owner 2026-11-11):** CLI-010 AC2, EXP-010 AC2 level 5 and AC4, EXP-012 AC1 track number, CLI-011 bit depth, PLAY-012 AC2, PLAY-040 AC2. Action (c), unchanged.
8. **EXP-021 AC3 and AC4:** the spec still says exact length with a count-in (owner accepted the deviation on 2026-11-14) and `--trainer` export is v1. Action (c): amend the spec text with the owner.

### Owner questions

_Both questions were answered by the owner on 2026-11-14: A is done in the frontend (M2-14), B is the additive `gap_unit` (M2-16)._

**A. SPEC-LOOP-012 AC2 "beats per loop" fallback in live playback (no tempo grid).** Render already has `--beats-per-loop` (it turns the loop into a grid-less beat length), but the engine has no equivalent: live, a count-in or a gap in beats without a grid is off. Recommendation: do not add engine API; derive the beat length in the frontend (`(B - A) / beats_per_loop`) and send it as a synthetic beat to the existing count-in/gap path, or simply make the TUI turn a "beats per loop" entry into a `TempoGrid` with that BPM and downbeat A (the loop then is beat-timed by definition). Size: about 80-120 lines in `apps/cli` plus tests, no engine or dsp change; or defer to the GUI milestone (M3) with the owner's OK.

**B. Gap in beats is stored as seconds (`gap_s`).** A gap given as `2b` or `1bar` is resolved at save time and comes back as fixed seconds, so it no longer follows a later tempo change or speed. Recommendation: add `gap_unit: Option<String>` ("s" default, "beat", "bar") and keep `gap_s` as the value in that unit (additive field, `extra` already tolerates old readers, so no version bump), and the same for pre-roll if the spec wants it (LOOP-032 AC1 names both). Size: about 60-100 lines (session model, `record_practice`, `practice::resolve`, tests), plus the spec/ADR note. Touches the session format, so it needs the owner's approval.
