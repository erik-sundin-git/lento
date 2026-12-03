<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Test cuts: `lento-engine` (owner, 2026-12-03)

Scope (owner): shrink only the slow tests; no tests removed. Unit tests are in the lib binary
(`audio::…`), integration tests in the `engine` binary (`transitions::…`).

| old test | kept in | reason |
|---|---|---|
| `audio::rt_tests::trainer_steps_land_on_100_wraps` | `audio::rt_tests::trainer_steps_land_on_50_wraps` | renamed; 101 passes in 0.5-point steps → 51 passes in 1-point steps, same 150 → 200 % range and ±2 ms rule. **AUDIT** (M2 LOOP-031 AC4, TRAIN-001 AC3) |
| `audio::render_vs_live::{render_matches_live_playback, render_with_effects_matches_live_playback, render_range_matches_live_playback_after_seek}` | same names | shrunk: 4 s → 2 s song (range starts at 0.8 s, not 1.5 s); all cases kept |
| `audio::transitions_audio::spec_play_011_ac2_seek_during_playback_leaves_at_most_50_ms` | same name | shrunk: periods 1024/2048/4096 → 1024/4096 (edges), the 20 s song written and decoded once, not per case |
| `audio::tests::loop_positions_and_wraps` | same name | shrunk: plays into the loop from 0.5 s, not 0, over 2.5 s, not 3.2 s (asserts ≥ 2 wraps at 70 %) |
| `transitions::transport_commands_in_every_state` | same name | faster: the rejected rows of one state share an engine (each row first asserts the state) |
