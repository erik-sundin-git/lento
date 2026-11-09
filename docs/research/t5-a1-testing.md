# T5-A1: Test Strategy and Audio Quality Assurance

Assumptions: Rust workspace (`core/` engine, `dsp/`, `cli/`, `gui/`, `xtask/`), Rubber Band (GPL) behind a `TimeStretcher` trait, and an `AudioBackend` trait with `cpal`/JACK/PipeWire and **`NullBackend`/`FakeDevice`** implementations. All tests are runnable with `cargo xtask test [--tier N]`. Agents must never "fix" a failing audio test by loosening a tolerance without a linked issue (enforced by CODEOWNERS on `tests/tolerances.toml`).

## 1. Test pyramid

| Tier | What | Tooling | Runs |
|---|---|---|---|
| T0 | Lint, fmt, `clippy -D warnings`, `cargo deny` (license/advisory) | clippy, cargo-deny | every push, <2 min |
| T1 | DSP unit + property tests | `cargo test`, `proptest` | every push |
| T2 | Engine integration with `FakeDevice`, CLI snapshots | `insta`, `trycmd`/`snapbox` | every push |
| T3 | Golden renders + objective audio metrics | `xtask audio-check` (Rust + small Python `-I` scripts using numpy/scipy) | every PR |
| T4 | GUI tests, RT-sanitizer, xrun stress, perf benchmarks, ViSQOL | xvfb, nightly toolchain, iai-callgrind | PR (label) + nightly |
| T5 | Fuzzing (decoders, project-file parser, CLI arg parser) | `cargo-fuzz` | nightly, 10 min/target |

### T1 DSP unit tests (concrete cases)
- **EQ**: feed a unit impulse (len 65536, 48 kHz) through each band config; FFT the response; compare to the analytic biquad transfer function `H(e^jw)` at 200 log-spaced points: **|error| ≤ 0.1 dB** in 20 Hz–20 kHz. Check gain at fc equals set gain ±0.05 dB, flat-setting EQ is identity (max abs diff ≤ 1e-6), and parameter changes mid-stream produce no step > -60 dBFS in the 2nd difference (smoothing works).
- **Channel ops**: center-panned 1 kHz sine through karaoke (L−R) → attenuation **≥ 60 dB** (float math; ≥ 40 dB after dither/int conversion); hard-panned sine retained within ±0.5 dB. Mono-sum, L/R swap, phase invert, L-only/R-only: exact-sample assertions.
- **Resampler/decoder**: decode reference WAV/FLAC/MP3/OGG of a known sine; frequency within ±0.5 cent, length within ±1 frame (MP3: account for encoder delay/padding via LAME tag).
- **Gain/volume ramp**: no discontinuity; ramp length = configured ±1 sample.

### T1 property tests (`proptest`)
- Any buffer size 1..=8192 and any split of an input into blocks gives the **same output** (block-size invariance) for EQ/channel ops (exact) and the full chain incl. stretcher (within -80 dB RMS diff, since Rubber Band is block-agnostic only in offline mode — test realtime mode with tolerance).
- Output never contains NaN/Inf for random params in their legal ranges, including extreme rate (0.25×–4×) and pitch (±24 st) and random abrupt changes.
- Silence in → silence out (≤ -120 dBFS) after latency flush; linearity for linear blocks (`f(a·x) = a·f(x)`).
- Loop region math: for arbitrary A<B and seeks, playhead always stays in [A,B) once looping and never skips/duplicates samples at the seam except inside the crossfade.

### T2 Engine integration with `FakeDevice`
`FakeDevice` drives the engine's audio callback synchronously from the test thread with a virtual clock (configurable block size, sample rate, optional jitter), captures all output into a `Vec<f32>`, and exposes `advance(frames)`. Tests script commands through the real lock-free command queue:
- State machine: `Stopped→Playing→Paused→Playing→Stopped`, seek while playing, load-while-playing, end-of-file → stop or loop, rate/pitch change while playing (assert parameter ramp, no click), A-B set/clear/nudge during playback, loop count, pre-roll/countdown.
- Assert both the event stream (engine→UI status messages: position, state) and the captured audio (via the metrics in section 2).
- Table-driven: one YAML file per scenario under `tests/scenarios/` so agents add cases without writing harness code.

### T2 CLI snapshot tests
`trycmd` files in `cli/tests/cmd/*.toml`: `--help`, `info file.wav` (JSON output), bad args (exit codes, stderr), `render --speed 0.5 --pitch -2 --loop 1.0:3.5 --eq ... -o out.wav` (snapshot the stdout/JSON report; audio checked by T3). Use `insta` with redactions for paths/timings. JSON output has a schema (`schemas/*.json`) validated in tests.

### T4 GUI tests
Keep the GUI a thin view over a `ViewModel` that is unit-tested headlessly (most logic lives here). Then: (a) toolkit test harness if available (e.g. `egui_kittest` with AccessKit queries, or Qt Test / Slint testing backend), (b) screenshot snapshots under `xvfb-run` with per-pixel tolerance (only a handful: main window, loop dialog, dark mode), (c) a smoke test: launch, open file, press play on `NullBackend`, assert position advances, quit with exit 0.

## 2. Objective audio metrics (`xtask audio-check`)
Implement as a Rust crate `audio-metrics` (FFT via `realfft`) so tests call it directly; each metric also emits JSON for CI artifacts/plots.

| Metric | Method | Pass criteria |
|---|---|---|
| Pitch preservation | Render 220/440/1000/3000 Hz sines at rates {0.25, 0.5, 0.75, 1.25, 2.0}; Hann FFT (N=16384) + parabolic peak interpolation on 10 windows across the file | peak within **±3 cents** of input; spurious peaks < -40 dB rel. fundamental (< -30 dB at 0.25×) |
| Pitch shift accuracy | Same sines, shift {-12,-5,-1,+0.5 (cents mode: +50c),+7,+12} | f = f0·2^(s/12) ±3 cents |
| Harmonic integrity | Sawtooth-ish 5-partial tone | partial ratios preserved ±5 cents |
| Chirp tracking | Log chirp 100 Hz→8 kHz; STFT peak track; expected f_out(t) = f_in(t·rate) | median error ≤ 5 cents, 95th pct ≤ 20 cents |
| Duration accuracy | Output frames vs `in_frames / rate` (offline, after latency compensation) | ±1 ms or ±0.05%, whichever larger; online mode ±1 block |
| Transient timing | Click train (every 250 ms); onset detection via energy envelope | onsets at `t/rate` ±5 ms; no doubled transients |
| Level | RMS of steady segments | within ±1 dB of input (±0.1 dB at rate 1.0 bypass) |
| Loop seam clicks | Loop a sine with A/B deliberately at non-zero crossings, and a music clip; compute 2nd-difference (or HPF > 8 kHz on a 1 kHz sine) energy in ±5 ms around each seam vs median of the rest | seam peak ≤ baseline + 6 dB; zero seams flagged across 100 iterations; also verify loop length = B−A ±1 sample over 100 loops (no drift) |
| Latency | Impulse through engine on `FakeDevice` (and loopback on JACK dummy); cross-correlate | measured = engine-reported latency ±1 sample (offline) / ±1 block (realtime); report value in ms |
| Bypass transparency | rate 1.0, pitch 0, EQ flat → engine should bypass stretcher | null test ≤ -120 dB |
| Perceptual regression | **ViSQOL v3** (Apache-2.0, audio mode, 48 kHz) of current render vs blessed golden; optional **PEAQ** via GstPEAQ (GPL) for ODG | MOS-LQO ≥ 4.5 vs golden (catches regressions, not absolute quality); ODG ≥ -1.0 for rate 1.0 paths |

Note: no ground truth exists for "a good time-stretch", so perceptual metrics compare against (a) blessed goldens and (b) a reference render from the pinned `rubberband` CLI with identical options, which catches integration bugs (wrong options, channel mix-ups, wrong latency compensation).

### Golden-file tests (offline render)
- `tests/golden/<case>/{input.ref, params.json, expected.flac, metrics.json}`; inputs are generated signals or corpus clips (≤ 15 s).
- Comparison is multi-criteria, never bit-exact: sample-aligned RMS difference ≤ -60 dB (deterministic DSP-only cases ≤ -100 dB); log-mel spectrogram L1 distance ≤ threshold; length equal ±1 ms; ViSQOL ≥ 4.5 (T4 only). Align by cross-correlation first (±1024 samples).
- Pin Rubber Band version and engine options (R3 "finer" vs R2 "faster") in `Cargo.lock`/vendored build; record both in `metrics.json`. Upgrading Rubber Band = re-bless PR with a metric diff table in the PR description.
- `cargo xtask bless <case>` regenerates and writes a diff report; CI fails if goldens change without the `golden-update` label.

### Real-time safety
- **assert_no_alloc** (Rust crate): install `AllocDisabler` as global allocator in test/debug builds; wrap the whole audio callback in `assert_no_alloc(|| ...)`. Every T2 scenario therefore also proves no allocation/free on the audio path, including parameter changes, seeks, loop toggles, and file switches (file switching must hand pre-allocated buffers over via the queue; deallocation is sent back to a non-RT "garbage" thread).
- **RealtimeSanitizer** (clang ≥ 20, `-fsanitize=realtime`): nightly job builds the C++ deps (Rubber Band) with RTSan and runs the Rust side via the `rtsan-standalone` crate (`#[nonblocking]` on the callback); flags malloc, `pthread_mutex_lock`, syscalls, I/O inside the callback. Run on the full T2 scenario suite with `NullBackend`.
- **Static guard**: `clippy.toml` `disallowed-types`/`disallowed-methods` in the `rt` module (`std::sync::Mutex`, `Vec::push`, `println!`, `Box::new`, `Arc::drop` patterns) plus a `#![deny]` on that module.
- **Xrun/underrun stress** (T4): `FakeDevice` in "deadline mode" measures callback wall time vs the block period at 64/128/256/1024 frames; run with `stress-ng --cpu $(nproc) --vm 1` in the background, and with randomized parameter automation (rate/pitch/EQ/seek every 50 ms) for 10 minutes. Report p50/p99/p99.9/max callback time; **fail if any callback > 70% of period at 256 frames** on the reference machine, or (on CI runners, noisy) > 3 deadline misses per 10 min at 1024 frames. Also a JACK `-d dummy -p 128` run counting xruns via the JACK xrun callback.

## 3. Test corpus
- **Generated (primary, in repo as generator code, not WAVs)**: `xtask gen-corpus` deterministically creates sines, multi-tone, log/linear chirps, click trains, white/pink noise, square/saw (band-limited), silence, DC offset, full-scale/clipped, stereo with independent L/R content, center/side-panned material, very short (10 ms) and long (60 min, perf only) files, 8/16/24/32f bit, 22.05/44.1/48/96 kHz, mono/stereo/5.1. Seeded RNG for noise.
- **Music clips (small, in repo, ≤ 30 s each, total < 50 MB, via Git LFS)**:
  - OK for a GPL repo: **CC0 / public domain** (best; e.g. Musopen PD recordings, Freesound CC0, Wikimedia Commons PD), **CC BY** (attribution in `tests/corpus/ATTRIBUTION.md`), **CC BY-SA 4.0** (one-way compatible with GPLv3; keep attribution + license notice).
  - Do **not** commit: CC **NC** (conflicts with GPL freedom-0 and distribution by others), CC **ND** (our derived renders/goldens are adaptations), "free for research" datasets such as **MUSDB18** and **MedleyDB** (NC). These may be used only via an opt-in download script (`xtask fetch-extended-corpus`) with SHA-256 checksums, never redistributed, results not stored as goldens.
  - Sources to screen per track (license varies per item): Free Music Archive, ccMixter, Jamendo (per-track), Freesound, Internet Archive netlabels, Musopen, Wikimedia Commons. Prefer stems/genres that stress stretching: solo piano (transients), acoustic guitar, drums, vocals a cappella, dense rock mix, bass-heavy electronic, orchestral.
- `tests/corpus/manifest.toml` per file: source URL, author, license SPDX id, SHA-256, duration, purpose. `cargo xtask check-corpus` fails CI on any missing/forbidden license field (reuses REUSE-tool conventions from T5 legal agent).

## 4. Performance benchmarks and CPU budgets
- `criterion` for wall-clock microbenchmarks (EQ per block, channel ops, full chain per 512-frame block, decoder throughput); **iai-callgrind** for instruction counts in CI (stable on shared runners). CI fails on > 5% instruction regression vs `main` baseline (stored as artifact).
- Reference machine budget (document as "4-core x86-64 laptop, ~2020"; track also on Raspberry Pi 5 nightly if available):
  - Realtime playback, stereo 44.1 kHz, rate 0.5, pitch +2, EQ on: **≤ 10% of one core** with R2 engine, **≤ 25%** with R3; idle/paused ≤ 1%.
  - Offline render: **≥ 20× realtime** (R2) / **≥ 5×** (R3) single-threaded; multi-file batch scales ≥ 3× on 4 cores.
  - Engine overhead excluding stretcher ≤ 2% of one core. Load-to-playable for a 5-min MP3 ≤ 300 ms (streamed decode), waveform overview ≤ 1 s.
  - Memory: ≤ 150 MB RSS for a 10-min stereo file.
- `xtask bench --report` writes JSON consumed by a GitHub Pages trend chart (`github-action-benchmark`).

## 5. CI on GitHub Actions (Linux)
- `ubuntu-24.04` runners; matrix: stable + MSRV; nightly job for RTSan/fuzz/long stress. Cache with `Swatinem/rust-cache`.
- Headless audio: all T1–T3 tests use `FakeDevice`/`NullBackend` (no OS audio needed; default `--features null-backend`). One integration job installs `jackd2` and runs `jackd -d dummy -r 48000 -p 256 &`, plus a PipeWire job (`pipewire` + `wireplumber` with a null sink in a `dbus-run-session`) to exercise real backends. Hosted runners lack the `snd-dummy` kernel module, so do not depend on ALSA hardware; ALSA `null` PCM via `~/.asoundrc` is an acceptable smoke test.
- GUI: `xvfb-run -a cargo test -p gui --features gui-tests`; upload screenshot diffs as artifacts on failure.
- Jobs: `lint` → `unit` (T1+T2) → `audio-check` (T3, uploads metrics JSON + spectrogram PNGs of failures) → `gui`, `bench` (iai), `rt-safety` (assert_no_alloc always; RTSan nightly). Required checks on PR: lint, unit, audio-check, gui, bench. Total PR wall time target < 15 min.
- Agent-facing rules: every new DSP feature PR must add (1) a unit test with an analytic expectation, (2) a FakeDevice scenario, (3) a golden case if it affects render output. A PR template checklist and `xtask check-coverage` (cargo-llvm-cov, ≥ 80% on `dsp/` and `core/`) enforce this.
