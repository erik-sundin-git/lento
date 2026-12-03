<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Test cuts: `lento-dsp` (owner, 2026-12-03)

Integration tests live in the `dsp` binary (`crates/dsp/tests/dsp/`); paths below are relative to it.

| old test | kept in | reason |
|---|---|---|
| `matrix::mode_matrices_match_the_spec` | `matrix::mode_and_balance_matrices_match_the_spec` | renamed (merged) |
| `matrix::balance_follows_the_ac1_formula` | `matrix::mode_and_balance_matrices_match_the_spec` | merged (5 representative balances) |
| `matrix::mid_ramp_retargets_do_not_click` | `matrix::ac2_mode_and_balance_changes_ramp_without_clicks` | merged; both click sweeps kept, signals 4 s→2.4 s and 1 s→0.5 s |
| `matrix::ramp_length_follows_the_sample_rate` | `matrix::ramp_takes_about_10_ms` | merged |
| `matrix::mono_now_waits_for_the_ramp` | `matrix::ramp_takes_about_10_ms` | merged |
| `matrix::balance_is_clamped_and_nan_ignored` | `matrix::many_channels_pass_through_and_odd_lengths_are_safe` | merged |
| `matrix::mono_processing_with_invert_sums` | `matrix::mono_processing_sums_to_both_ears` | merged |
| `chain::engine_that_delivers_nothing_gives_silence` | `chain::source_underrun_and_end_are_reported` | merged |
| `chain::quality_maps_to_engines` | `stretch::spec_play_040_latency_per_engine` | merged |
| `stretch::rejects_bad_input_without_panicking` | `stretch::process_after_final_chunk_is_refused_until_reset` | merged |
| `eq::preamp_applies` | `eq::peaking_band_gain_at_centre_and_one_octave_away` | merged |
| `eq::bands_above_045_rate_are_off` | `eq::shelves` | merged |
| `eq::zero_channels_is_a_no_op` | `eq::non_finite_input_recovers` | merged |
| `limiter::ac4_gain_reduction_is_reported` | `limiter::ac3_lookahead_and_release_times` | merged |
| `loudness::tests::level_changes_track_one_to_one` (unit) | `loudness::tests::reference_tone_reads_minus_23` | merged; tones 10/5 s → 4/3 s |
| `loudness::tests::gain_reaches_target` (unit) | `loudness::tests::reference_tone_reads_minus_23` | merged |
| `loudness::tests::relative_gate_ignores_quiet_passage` (unit) | `loudness::tests::tech_3341_case_4_both_gates` | merged; 10+10 s → 5+5 s |
| `loop_reader::no_seam_clicks_with_pre_roll_every_pass` | `loop_reader::no_seam_clicks_on_a_tone_at_50_100_150` | merged; wraps 10→5 (no pre-roll) and 4→3 (pre-roll), all three speeds kept. **AUDIT** (M2 LOOP-002 AC2 cites "10 wraps") |
| `loop_reader::beat_and_pass_length_hold_across_the_wrap` | same name | shrunk: 9→5 passes. **AUDIT** (M2 LOOP-002 AC4, LOOP-031 AC4 cite "9 passes") |
| `loop_reader::a_started_fade_finishes_into_the_old_a_and_a_seek_cancels_it` | `loop_reader::changes_apply_at_the_next_wrap_and_a_b_behind_wraps_at_once` | merged |
| `gap::a_huge_beat_is_clamped` | `gap::process_never_allocates_with_gap_and_count_in` | merged |
| `gap::a_count_in_after_a_seek_lands_one_beat_before_a` | `gap::count_in_ends_one_beat_before_a` | merged |
| `gap::count_in_ends_one_beat_before_a` | same name | shrunk: 6→4 (speed, pre-roll) cases per engine: every speed once, both pre-roll settings at 50 % |
| `chain_fx::left_before_start_plays_left_from_the_first_frame` | `chain_fx::left_mid_stream_one_channel_engine_plays_only_left` | merged |
| `chain_fx::reset_effects_clears_the_eq_tail` | `chain_fx::a_new_chain_starts_at_its_volume_and_eq` | merged |
| `chain::output_is_independent_of_block_size` | same name | shrunk: block sizes 64/333/1000/4096 → 64/333/4096 |
| `budget::history_suffices_at_192_khz` | same name | shrunk: timeline 8 s → 4 s (1 s steady, 1 s bypass, swap at 2.5 s) |
| `stretch::spec_play_020_offline_duration_exact` | same name | shrunk: 1 s → 0.5 s input |
| `limiter::ac1_ceiling_holds_at_plus_24_db`, `limiter::ac2_signal_below_ceiling_passes_unchanged` | same names | shrunk: 2 s → 1 s signals |
