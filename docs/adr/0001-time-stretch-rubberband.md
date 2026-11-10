# ADR 0001: Time-stretch with Rubber Band through our own C-API bindings

- Status: accepted (owner, 2026-11-09)
- Date: 2026-11-09

## Context
PLAN.md §2 picks Rubber Band v3. It uses the R3 "finer" engine for playback and export, and R2 "faster"
while the speed slider is dragged and in low-CPU mode. The engine sits behind a `Stretcher` trait, and
Signalsmith Stretch is the second engine. M0 spike 1 had two jobs: build our own bindings, and
measure R2 against R3 for CPU, latency, pitch, duration and live parameter changes. `t2-a1` gave
indicative figures that the spike was meant to confirm: R3 costs about 3–5× R2, and R3 delay is
about 100–200 ms.

Spike 1 (`spikes/rubberband/`) did the following:
- It generated bindings with bindgen over `rubberband/rubberband-c.h` (Rubber Band 4.0.0 from the
  flake), linked through pkg-config, with an optional `static` feature for `librubberband.a`.
- It wrapped them in a safe `RubberBand` struct implementing a draft `Stretcher` trait: `configure`,
  `set_time_ratio`/`set_speed`, `set_pitch_scale`, `latency` (start pad and start delay),
  `samples_required`, `process`, `available`, `retrieve` and `reset`.
- It drove the engine like the planned DSP thread does: a pull loop that makes 512-frame output
  blocks, with the C++ `malloc` family interposed to count every heap allocation.

## Decision
1. **Confirm Rubber Band, our own bindgen wrapper over the C API, with R3 as the default engine.** R3
   held pitch within ±0.05 cents at every speed from 25% to 200% and at every pitch shift tested. Offline (studied) mode was frame-exact
   on duration. Parameter changes caused no clicks.
2. **Change the PLAN.md fallback: use R3 with `OptionWindowShort` ("R3 short"), not R2, while
   dragging and in low-CPU mode.** On this machine R3 short is cheaper than R2 (3–6% of a core
   against 4–12%). Its start delay is 26.7 ms against 21.3 ms. It keeps pitch exact, does not
   allocate on parameter changes, and its worst block is 9 ms against R2's 12.5 ms. With
   its default transient mode (Crisp), R2 **fails the ±3-cent pitch test**: the mean is off by up to 34 cents, and
   it varies by ±35 cents across windows. It also allocates inside `set_time_ratio`.
   R2 stays available behind the trait, but only with `OptionTransientsMixed` (which passes the
   pitch test), and it is not used in the default paths.
3. **Results that contradict PLAN.md §2/§6 and `t2-a1`:**
   - "R3 is ~3–5× R2 on CPU" is wrong for 4.0.0 on this machine. R3 standard costs 5–20% of a
     core, and R2 costs 4–12%: about 1–2×.
   - "R3 delay ~0.1–0.2 s" (§6 risk) does not match the start delay: R3 standard reports
     2048 frames (42.7 ms at 48 kHz), and R3 short 1280 (26.7 ms). How long a slider change takes
     to become audible was **not** measured; that is left to the M1 engine test.
   - R3's worst-case block time (13–22 ms) is longer than a 512-frame block (10.7–11.6 ms). This
     **confirms** the render-ahead DSP thread in PLAN.md. R3 short (≤ 9.2 ms) and R2 (≤ 12.5 ms) are
     close to the budget, so the in-callback option for R2 that `t3-a2` suggests is not safe either.
4. **Real-time rules for the adapter** (they come from the allocation check):
   - Prewarm on construction. A fresh R3 instance makes 40 091 (standard) or 14 786 (short)
     allocations, spread over its 3rd to 10th `process()` call. This looks like lazy FFT and buffer setup.
     After that, and also after `reset()` and re-priming, `process()`/`retrieve()` make **0** allocations. `configure()`
     must therefore feed about 10 blocks of silence and then `reset()` on a non-RT thread.
   - `reset()` itself allocates 2 blocks (R3). A seek must not call it on the DSP thread. Instead, swap in a
     spare instance that was reset off-thread. This fits the two-instance seek crossfade in `t2-a1` §5.
   - With R3, `set_time_ratio` and `set_pitch_scale` made 0 allocations. With R2, ratio changes allocated 8 times over 9 calls.
   - Use `OptionThreadingNever` and the default debug level 0 (no logging).
5. **Alignment recipe (offline export):** feed `get_preferred_start_pad()` zeros, drop
   `get_start_delay()` output frames, send `final`, and **truncate to `round(len / speed)`**. In
   real-time mode, RB emits extra frames after `final`: +3 000 to +10 000 frames for R3, and about pad × (ratio − 1) for
   R2. Studied offline mode was exact (0 frames) for every engine and speed, so export uses
   offline mode as `t2-a2` §4 suggests. Keep it behind a flag, since it sounds slightly different from playback.
   **Amended by the owner, 2026-11-10:** export defaults to **real-time mode**, the same as live playback,
   so that SPEC-EXP-001 AC1 (render matches playback within −60 dBFS) holds. Exact length comes from this
   recipe's truncation to `round(len / speed)`. Studied offline mode becomes an opt-in export flag. Reason:
   M1-09c measured a live-vs-render residual of −16 dBFS (best, 70% −2 st) and −5 dBFS (fast) with offline
   export: loudness and spectrum matched, phase did not.
6. **Linking (amended by the owner, 2026-11-09):** link the **system** librubberband through pkg-config by
   default (Nix and distro builds), with an opt-in `static` feature for bundles (Flatpak, AppImage) that
   want `librubberband.a`. With the Nix build, FFTW and libsamplerate stay
   dynamic (both are GPL-compatible).

**Owner amendment (2026-11-09), quality modes:** the user-facing modes are `best` (R3 finer) and `fast`
(R3 short-window). `balanced` (R2) is dropped from the UI, CLI and config: it is no cheaper than R3 short,
and its live speed changes allocate. R2 TransientsMixed stays available internally.

## Consequences
- The `dsp` adapter adds a prewarm step, a spare instance for seeks, and truncation at end of
  stream. Each of these gets an `assert_no_alloc` test.
- The GUI and CLI speed-drag mode only rebuilds an instance (R3 short ↔ R3) after the drag ends, with
  an output crossfade, because engine and window are fixed at construction.
- The `t5-a1` "transient timing ±5 ms" test needs care. After the alignment recipe, a single click's
  peak lands exactly at 100% speed, but up to −20 ms off (R3, 25%) or +12 ms (R2, 25%) at extreme speeds.
  Part of this is the peak-picking method on stretched clicks. M1 should use an energy-onset detector and
  set the tolerance per speed. Do not loosen the tolerance silently.
- C API gaps compared with C++: there is no custom `Logger` (only a global debug level) and no allocator hook. The
  diagnostic calls (`getInputIncrement`, `getPhaseResetCurve` and others) are missing too. Nothing we need is missing:
  `get_preferred_start_pad`, `get_start_delay`, `get_samples_required`, `set_max_process_size`,
  `get_engine_version`, `reset`, `study` and the formant options are all exposed. `get_latency` returns the same value as
  `get_start_delay`. The C API also exposes `rubberband_live_*` (the LiveShifter: pitch only, fixed
  block). That is an option for a low-latency, pitch-only path at 100% speed.
- Signalsmith Stretch stays the second engine. Nothing here forces it into M1.

## Evidence
Machine: Intel i7-8650U (4C/8T laptop, turbo on, so CPU numbers vary by about ±30% between runs; min of 3
runs reported). NixOS, Rubber Band 4.0.0 (engine version 3), rustc 1.99.1. Options:
`RealTime | ThreadingNever | ChannelsTogether | PitchHighConsistency`. Run: `cd
spikes/rubberband && nix develop ../.. -c cargo run --release`. Full output: `spikes/rubberband/RESULTS.md`.

**(a) CPU, as thread CPU seconds per second of output** (10 s stereo mix of sine + chirp + clicks,
512-frame output blocks). Block max is the worst time to produce one 512-frame block. The budget is 10.7 ms at 48 kHz.

| engine | 25% | 50% | 75% | 100% | 150% | 200% | worst block (ms) |
|---|---|---|---|---|---|---|---|
| R2 crisp, 48 kHz | 9.2% | 10.0% | 9.1% | 6.7% | 10.5% | 11.9% | 12.5 |
| R2 mixed, 48 kHz | 5.8% | 5.7% | 6.0% | 3.6% | 6.1% | 7.3% | 6.4 |
| R3 finer, 48 kHz | 5.3% | 7.7% | 9.0% | 8.6% | 13.5% | 20.3% | **22.0** |
| R3 short, 48 kHz | 3.5% | 3.4% | 4.6% | 6.0% | 5.4% | 5.9% | 9.2 |
| R3 finer, 44.1 kHz | 5.0% | 7.1% | 8.4% | 7.8% | 11.0% | 13.7% | 21.9 |
| R3 short, 44.1 kHz | 3.0% | 2.9% | 3.4% | 3.1% | 4.3% | 4.8% | 8.7 |

Put as multiples of real time: R3 finer runs at 5–20×, R3 short at 17–34×, and R2 at 8–28×.

**(b) Latency.** The values do not depend on the ratio, and are the same before and after processing starts:

| engine | start pad (in) | start delay (out) | ms @ 48 kHz | click-peak offset after recipe, 25% / 50% / 100% / 200% (frames) |
|---|---|---|---|---|
| R2 | 1024 | 1024 | 21.3 | +594 / −450 / 0 / +175 |
| R3 finer | 2048 | 2048 | 42.7 | −960 / −268 / 0 / +5 |
| R3 short | 1280 | 1280 | 26.7 | +720 / −320 / 0 / −152 |

**(c) Pitch of a 440 Hz sine, 48 kHz.** Mean error measured with a 65536-point FFT and by zero crossings. The spread is over 8192-point windows.
The estimator's own bias is −0.045 cents.

| engine | 25% | 50% | 75% | 150% | 200% | ±3 cents? |
|---|---|---|---|---|---|---|
| R2 crisp | −5.6 (±26) | −11.2 (±29) | 0.0 (±12) | +25.8 (±35) | −16.5 (±23) | **fail** |
| R2 mixed | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | pass |
| R3 finer / short | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 | pass |

Pitch shift while stretched (+3 st at 75%, −5 st at 50%, +12 st at 100%, +1 st at 25%): R3 was within
0.03 cents in every case. R2 crisp was off by −7.5 cents (−5 st at 50%) and −18.4 cents (+12 st), so it fails.

**(d) Duration** (10 s at 44.1 kHz, frames compared with `round(len / speed)`):
- Studied offline mode: **0 frames** for every engine and every speed from 25% to 200%.
- Real-time mode with pad, drop and `final`, without truncation: R2 +2232 / +1024 / 0 / −512 frames at 25% / 50% / 100% / 200%.
  R3 finer +10 080 / +6 258 / +3 928 / +3 097. R3 short +6 240 / +3 760 / +1 624 / +1 651.

**(e) Changes mid-stream.** Input was a 0.5-amplitude 440 Hz sine, 12 s at 48 kHz. New values were applied
from the processing thread before each `process()` call:
- "steps": the speed jumps every second of input through 100, 50, 75, 25, 150 and 200%.
- "ramp": the speed changes every block, 100→25→100% over 8 s, like a slider drag.
- "pitch steps": 0, +2, −3, +7, 0 and −12 st at 75% speed.

The output was checked for 10 ms RMS against the ideal (1.0 is perfect), for the largest 2nd difference against an ideal
sine (a click would be ≫ 1; pitch steps raise it to about 2.3 just because the frequency goes up), and for the pitch during the ramp.

| engine | steps: RMS min–max, d2 | ramp: RMS min, pitch range | pitch steps: RMS min |
|---|---|---|---|
| R2 crisp | 0.34–1.04, 1.05 | 0.37, −28..+30 cents | 0.17 |
| R2 mixed | 0.40–1.04, 1.05 | 0.55, −11..+20 cents | **0.08** (dropout) |
| R3 finer | 0.84–1.14, 1.15 | 0.62, −17..0 cents | 0.94 |
| R3 short | 0.84–1.10, 1.13 | 0.90, −1.6..+6.7 cents | 0.89 |

None of the engines produced clicks or NaN, and the output length followed the ratio schedule. R2 also wobbles in level at a
constant 50% speed (RMS min 0.36 crisp, 0.84 mixed, against 0.99 for R3).

**Allocations** (process-wide malloc interposition; the sanity check counted 3004 allocations in `rubberband_new`):

| engine | fresh instance, first 10 calls | steady process/retrieve | after reset + re-prime | `reset()` | `set_*()` |
|---|---|---|---|---|---|
| R2 | 0 | 0 | 0 | 0 | 8 in 9 ratio changes |
| R3 finer | 40 091 (calls 3–10) | 0 | 0 | 2 | 0 |
| R3 short | 14 786 (calls 3–10) | 0 | 0 | 2 | 0 |
