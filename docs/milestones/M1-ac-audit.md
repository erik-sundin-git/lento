# M1 AC audit (MVP ACs of in-scope requirements)

Paths: CLI = apps/cli/tests/cli.rs; RT = crates/render/tests/render.rs; DT = crates/decode/tests/decode.rs; STR = crates/dsp/tests/stretch.rs; CH = crates/dsp/tests/chain.rs; LIM = crates/dsp/tests/limiter.rs; SW = crates/dsp/tests/switch.rs; ENG = crates/engine/{tests,src/audio/tests.rs}; CFG = crates/config/tests/layering.rs.

| AC | status | test / note |
|---|---|---|
| CLI-001 AC1 | TESTED | CLI::help_snapshots, version_works_and_export_is_an_alias |
| CLI-001 AC2 | PARTIAL | CLI::render_json_progress_events (events to stderr with `-o -`), clamp warnings read from stderr; no explicit "nothing human on stdout" check |
| CLI-001 AC3 | PARTIAL | `--progress always` used in sigint test; `auto` TTY detection and `never` untested |
| CLI-001 AC4 | UNTESTED | only no_color_after_double_dash_is_not_a_flag; NO_COLOR env and --no-color effect not checked |
| CLI-002 | PARTIAL | -q, --json, --config, --quality tested; -v only parsed; --session/--no-session parsed but unused (no session crate) |
| CLI-003 AC1 | PARTIAL | codes 1,2,3,4,5,130 tested (CLI::usage_errors_exit_2, missing_input_exits_3, undecodable_input_exits_4, render_writes_the_expected_length, broken_default_config..., sigint_cancels_...); 6 (audio device) untested (no play in M1); 5 "cannot be written" untested |
| CLI-003 AC2 | TESTED | CLI::out_of_range_values_are_clamped_with_a_warning; CFG (file clamp); types speed.rs |
| CLI-004 flags | PARTIAL | -s/-p/--range/--from/--to/--ss/--bypass tested; --loop/--pre-roll/--gap/--count-in/--beats-per-loop parsed then refused "not supported yet" (loop export is v1) |
| CLI-004 AC1 | NOT IMPLEMENTED | --save / session override not wired (no session crate) |
| CLI-010 AC1 | TESTED | RT::spec_exp_001_length_exact_at_several_speeds (70%), CLI::render_offline_stretch... (70%, 22857 frames); CLI uses 50% for default path |
| CLI-010 AC2 | NOT IMPLEMENTED | stdin / --input-type refused as "not supported yet" |
| CLI-010 AC3 | PARTIAL | CLI::render_to_stdout_is_a_wav_stream (0xFFFFFFFF sizes); refusal to write to a terminal (exit 2) untested |
| CLI-010 AC4 | TESTED | CLI::render_json_progress_events (progress/done/error, schema, events to stderr with -o -) |
| CLI-010 AC5 | PARTIAL | --dry-run only checked for the offline_stretch field (CLI::render_offline_stretch_is_opt_in...); output names not checked |
| CLI-010 flags | PARTIAL | --rate refused (not implemented); --bits/-t/-y/--tags/--offline-stretch tested |
| CLI-011 AC1 | PARTIAL | CLI::info_json_for_generated_fixture (text form); bit depth is null (SongInfo lacks it); session status always "none" |
| CLI-011 AC2 | TESTED | CLI::info_json_for_generated_fixture, info_json_partial_failure_keeps_array_aligned |
| CLI-030 AC1 | TESTED | CFG::spec_cli_030_ac1_sections; crates/config/tests/xdg.rs |
| CLI-030 AC2 | TESTED | CFG::spec_cli_030_ac2_environment (CONFIG, SESSION_DIR, LOG), ac3_precedence_table (DEVICE) |
| CLI-030 AC3 | TESTED | CFG::spec_cli_030_ac3_*; CLI::explicit_config_file_warns_on_unknown_keys... |
| DSP-001 order (MVP stages) | PARTIAL | CH::output_is_independent_of_block_size, limiter_is_the_last_stage_of_the_chain; no explicit stage-order test; loop reader stage not in M1 |
| DSP-001 AC1 | n/a | EQ is v1 stage (out of scope) |
| DSP-001 AC2 | PARTIAL | volume: 20 ms ramp (CH::volume_sweeps_do_not_click...), no 50 ms latency assertion; EQ is v1 |
| DSP-001 AC3 | deferred | waveform display, GUI (M3) |
| DSP-002 AC1 | PARTIAL | EQ not present; same click detector applied to volume and speed/pitch sweeps (CH::volume_sweeps..., speed_and_pitch_sweeps...) |
| DSP-002 AC2 | TESTED | CH::process_does_not_allocate; crates/dsp/tests/no_alloc.rs |
| DSP-030 AC1 | TESTED | LIM (full-scale sine +24 dB), CH::limiter_is_the_last_stage_of_the_chain |
| DSP-030 AC2 | TESTED | LIM (pass-through null) |
| DSP-030 AC3 | PARTIAL | look-ahead/release tested in LIM; "latency included in position reporting" only via engine position code (no explicit test) |
| DSP-030 AC4 | PARTIAL | gain reduction reported and threshold tested (LIM, CH); GUI indicator is M3 |
| DSP-030 AC5 | TESTED | LIM, CH |
| DSP-030 AC6 | TESTED | CH::limiter_is_the_last_stage_of_the_chain, RT::spec_exp_003_bypass_and_limiter |
| DSP-031 | TESTED | LIM, CH (hard clamp +/-1.0) |
| EXP-001 AC1 | TESTED | crates/engine/tests/render_vs_live.rs::render_matches_live_playback (<= -60 dBFS, 3 cases); no mid-song/range case (follow-up) |
| EXP-001 AC2 | PARTIAL | RT::spec_exp_001_no_start_latency_and_pitch_kept (whole song only; range start vs source time untested) |
| EXP-001 AC3 | TESTED | RT::spec_exp_001_length_exact_at_several_speeds, _offline_stretch_is_opt_in_and_exact |
| EXP-001 AC4 | PARTIAL | crates/render/tests/budget.rs, #[ignore], run by `xtask bench-check` (8.0x best); not in default test run |
| EXP-002 AC1 | TESTED | RT::spec_exp_002_repeated_exports_are_byte_identical (WAV16/24/32f, FLAC16/24) |
| EXP-002 AC2 | TESTED (implicit) | render tests run headless with no device; no explicit assertion |
| EXP-003 AC1 | TESTED | RT::spec_exp_003_bypass_and_limiter, spec_exp_001_* (speed/quality) |
| EXP-003 AC2 | n/a | loop export is v1 (SPEC-EXP-021) |
| EXP-003 AC3 | UNTESTED | no test for mono-song -> mono output; tests use stereo |
| EXP-010 AC1 | TESTED | RT::spec_exp_010_wav_depths_and_dither |
| EXP-010 AC2 | PARTIAL | RT::spec_exp_010_flac_round_trip_matches_wav (16/24); "level 5" not met (flacenc has no level) |
| EXP-010 AC3 | TESTED | RT::spec_exp_010_wav_depths_and_dither |
| EXP-010 AC4 | NOT IMPLEMENTED | output resampling (--rate refused) |
| EXP-010 AC5 | TESTED | RT::spec_exp_010_format_from_extension |
| EXP-012 AC1 | PARTIAL | RT::spec_exp_012_tags (title/artist/album in FLAC and WAV); track number not copied |
| EXP-012 AC2 | TESTED | RT::spec_exp_012_tags, bypass_hides_speed_and_pitch_in_title_and_name |
| EXP-012 AC3 | TESTED | RT::spec_exp_012_tags (tags disabled -> no LIST), CLI --tags none |
| EXP-020 AC1 | TESTED | RT::spec_exp_020_range_length_and_fades, CLI::render_range_flac_and_directory_output (@marker resolution: CLI::render_bad_arguments_exit_2 rejects unknown only; session markers not available) |
| EXP-020 AC2 | TESTED | RT::spec_exp_020_range_length_and_fades, CLI::render_range_flac_... |
| EXP-020 AC3 | TESTED | RT::spec_exp_020_range_length_and_fades |
| EXP-031 AC1 | PARTIAL | RT::spec_exp_031_name_template; {marker}, {loop}, {n} fields not meaningful until sessions/loop export |
| EXP-031 AC2 | TESTED | RT::spec_exp_031_overwrite_and_input_rules; CLI::render_writes_the_expected_length (exit 5, -y) |
| EXP-031 AC3 | TESTED | RT::spec_exp_031_overwrite_and_input_rules |
| EXP-031 AC4 | TESTED | RT::spec_exp_031_..., spec_exp_040_progress_and_cancel; CLI::sigint_cancels_with_130_and_leaves_no_files |
| EXP-040 AC1 | PARTIAL | RT::spec_exp_040_progress_and_cancel (many monotone reports, ends at 1.0); no wall-clock >= 1/s check |
| EXP-040 AC2 | PARTIAL | cancel tested (RT, cancel_during_study_returns_promptly, CLI sigint); 1 s bound not asserted |
| PLAY-001 AC1 | PARTIAL | DT (WAV, FLAC, MP3, Ogg, M4A decode to reference length); not every sub-format (e.g. 192 kHz FLAC, 32f WAV, VBR) |
| PLAY-001 AC3 | TESTED | DT (decoded prefix readable while decoding) |
| PLAY-001 AC4 | TESTED | DT::errors..., ENG loading.rs::load_error_keeps_the_current_song |
| PLAY-001 AC5 | TESTED | DT (short file rejected, ADR 0002 test) |
| PLAY-001 AC6 | UNTESTED | no mono or >2-channel test, no downmix code found (engine maps channels, MAX_CHANNELS) |
| PLAY-001 AC7 | TESTED | DT (cancel, drop cancels), ENG loading.rs::second_load_cancels_the_first |
| PLAY-002 AC1 | TESTED | DT (click at same frame), crates/decode/tests/trims.rs |
| PLAY-002 AC2 | TESTED | DT (seek to 5 s = frame 240000) |
| PLAY-003 | TESTED | DT (duration, rate, channels, codec, tags, file name fallback); window title/TUI header is M2/M3 |
| PLAY-010 AC1 | TESTED | ENG src/audio/tests.rs::play_pause_resume_positions_within_1_ms |
| PLAY-010 AC2 | TESTED | ENG tests/transitions.rs::transport_commands_in_every_state (stop returns to last start); "or loop A" untested (loops v1/M2) |
| PLAY-010 AC4 | TESTED | ENG tests/audio.rs::the_song_end_pauses_at_the_end, audio/tests.rs::end_of_song_is_reported_when_heard |
| PLAY-010 AC5 | UNTESTED | 5 ms fade implemented (rt.rs FADE_SECS); no click/fade assertion |
| PLAY-011 AC1 | PARTIAL | absolute seek tested (ENG seek_positions_within_1_ms); relative +/-2/10 s is a frontend concern |
| PLAY-011 AC2 | UNTESTED | no gap <= 50 ms measurement |
| PLAY-011 AC3 | NOT IMPLEMENTED | no "play from last start point" command in engine api |
| PLAY-011 AC4 | TESTED | ENG transitions.rs::seek_clamps_and_pause_keeps_the_playhead |
| PLAY-012 AC1 | PARTIAL | position within 1 ms in null-backend tests; real loopback is manual |
| PLAY-012 AC2 | NOT IMPLEMENTED | manual output offset (M1 follow-up); the >= 30 Hz event is tested in ENG tests/audio.rs |
| PLAY-020 AC1 | TESTED | types speed.rs, STR::spec_play_020_clamped_value_reported_back, ENG loading.rs::params_are_clamped_and_echoed |
| PLAY-020 AC2 | TESTED | STR::spec_play_020_pitch_held_across_speeds |
| PLAY-020 AC3 | PARTIAL | no-click tested (CH::speed_and_pitch_sweeps_do_not_click); 250 ms latency not measured |
| PLAY-020 AC4 | TESTED | types speed.rs::spec_play_020_ac4_speed_examples; +/-5/+/-1 steps and reset are frontend |
| PLAY-020 AC5 | deferred | GUI slider (M3) |
| PLAY-021 AC1 | TESTED | CH::neutral_settings_null_against_the_input, bypass_nulls_against_the_input |
| PLAY-021 AC2 | PARTIAL | re-entering neutral in CH::neutral_settings...; SW covers bypass toggles; no explicit click check on neutral toggle |
| PLAY-030 AC1 | TESTED | STR::spec_play_030_pitch_shift_accuracy, types pitch.rs |
| PLAY-030 AC2 | TESTED | STR::spec_play_030_pitch_shift_accuracy; RT::spec_exp_001_no_start_latency_and_pitch_kept (duration by speed alone: STR::spec_play_020_offline_duration_exact) |
| PLAY-030 AC4 | TESTED | types pitch.rs::spec_play_030_ac4_pitch_examples, _pitch_clamped |
| PLAY-030 AC3 | deferred | step/reset buttons are frontend |
| PLAY-040 AC1 | TESTED | SW::(quality swap, <= 20 ms, no click) crates/dsp/tests/switch.rs; ENG tests/audio.rs::playing_streams_positions_and_survives_a_quality_change |
| PLAY-040 AC2 | NOT IMPLEMENTED | `fast` while dragging (M1 follow-up; "MAY" requirement) |
| PLAY-040 AC3 | manual | listening test |
| PLAY-041 AC1 | TESTED | CH::bypass_nulls_against_the_input (chain; loop part n/a), RT::spec_exp_003_bypass_and_limiter |
| PLAY-041 AC2 | TESTED | SW::bypass toggles (no jump/repeat, no click), CH::bypass_nulls... (settings kept) |
| PLAY-050 AC1 | PARTIAL | CH::volume_sweeps_do_not_click_and_reach_their_targets (mute, 0 dB, clamp at 0); 0.5 dB steps and taper are frontend |
| PLAY-050 AC2 | TESTED | CH::volume_sweeps_do_not_click_and_reach_their_targets |
| PLAY-050 AC3 | UNTESTED | render has no volume setting (so not applied); no test asserts it |
