<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# M5-01: dsp beat timing on some CI CPUs

**Cause: measurement.** The two tests timed beats with `lento_testkit::onsets`, which marks
an onset at the first sample above a -60 dBFS floor. Over the silence between clicks that
sample is Rubber Band R3's low pre-ringing, about 7 ms ahead of the click at 150 %
(13–19 ms at 50 %). Whether a pre-ring ripple crosses -60 dBFS is a hair trigger: a
different CPU's floating point (FFT/SIMD paths) flips it, and the onset jumps by the
pre-ring length while the click itself does not move.

## Evidence (host, i7-8650U; loop [0.5, 1.5) of the 240 BPM click track, 5 passes)
- Floor onsets vs audible onsets (`audible_onsets`, timed at -10 dB below the peak):
  lead 7.0–7.8 ms at 150 %, 15–19 ms at 50 %, -0.2 ms at 100 % (no pre-ring).
- Inaudible input changes, beat-interval error in ms (floor detector / audible):
  - 150 %, gain × 1.001: -5.7 +0.3 +5.4 repeating / all within ±0.1.
  - 150 %, 1 LSB dither (3 seeds): up to ±4.5 / within ±0.9.
  - 50 %, gain × 0.999: +13.0 -10.0 / within -2.3…+1.4 (unchanged pattern).
- One onset late by the pre-ring, the next back on the grid, no drift: the CI pattern
  (0.1742/0.1606 s; 7.5 ms ≈ the 150 % pre-ring lead). With gain × 1.001 the old
  detector reproduces it on the host: 0.1720/0.1610 s, and "interval 2: 0.0054 at 1.5".
- The output timing itself is stable: audible onsets move ≤ 0.9 ms under all perturbations.
  So R3 transient placement is not the cause; no stretcher setting needs to change.

## Fix (this branch, tests only; no `crates/dsp/src` change)
- `gap::beats_keep_time_across_the_gap` and `loop_reader::beat_and_pass_length_hold_across_the_wrap`
  (via `beats`) time beats with `audible_onsets`. The ±2 ms (LOOP-032 AC3, LOOP-031 AC4)
  and ±1 ms (LOOP-002 AC4) tolerances are unchanged; at 50 % the measured in-pass jitter
  drops (≤ ~2.3 ms instead of up to 13 ms), so that check is now tighter, not looser.
- New: `gap::gap_beat_timing_ignores_inaudible_input_changes` and
  `loop_reader::beat_timing_ignores_inaudible_input_changes` run the same checks on the
  click track × 1.001, × 0.999 and with 1 LSB dither. Both fail with the floor detector
  (verified) and pass with the fix.

## Follow-ups (not done here; outside this issue's files)
- Other users of floor-timed `onsets` on stretched audio may carry the same hair trigger:
  `crates/dsp/tests/dsp/{stretch,switch}.rs`, `gap.rs` (count-in test, line ~231),
  `crates/render/tests/render/looping.rs`, `crates/engine/src/audio/rt_tests.rs`.
- The "onset 0 … R3's start-up can place it a few ms off on some CPUs" comments in both
  tests are likely the same effect; with audible onsets they could include interval 0 again.
- Consider documenting in `testkit::onset` that `onsets` is not for timing stretched audio.
