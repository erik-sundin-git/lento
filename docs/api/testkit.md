# slowdown-testkit
Test helpers: generated signals, audio measurements, click/onset detection, format fixtures, and an allocation checker. DEV-DEPENDENCY ONLY (`slowdown-testkit = { path = "../testkit" }`). Package `slowdown-testkit`. All analysis fns take mono `&[f32]` and a rate in Hz.

## Public API
```rust
// crate root re-exports
fixture(name: &str) -> Option<PathBuf>
find_clicks(x: &[f32], sr: u32) -> Vec<usize>;  assert_no_clicks(x: &[f32], sr: u32)
onsets(x: &[f32], sr: u32) -> Vec<f64>;  assert_onsets(found: &[f64], expected: &[f64], tolerance: f64)   // seconds
audible_onsets(x, sr) -> Vec<f64>   // each onset moved to the first 1 ms window within AUDIBLE_ONSET_DB (-10) of the transient's peak: skips low pre-ringing of stretched transients
assert_no_seam_clicks(x, sr, first_seam: usize, period: usize, wraps: usize)   // seam::; frames; panics listing failed wraps; clicks within 2 ms of a seam
seam::seam_clicks(x, sr, first_seam, period, wraps, tol_frames) -> Vec<SeamClick{wrap,frame,offset,jump}>
bpm_click_track(sr, secs, bpm, beats_per_bar /*0 = no accent; else bar-start amp, others amp/2*/, amp) -> Vec<f32>;  seam::beat_period(bpm, speed) -> f64
onset_tolerance(speed) -> f64   // seconds: 5 ms at >=50%, linear to 20 ms at <=25% (ADR 0001)
assert_beat_intervals(found: &[f64], bpm, speed, tolerance)   // every interval == 60/(bpm*speed) +- tol (spec uses 2 ms across wraps)
pitch_cents(x: &[f32], sr: u32, reference_hz: f64) -> f64;  assert_duration(actual: usize, expected: usize, tolerance: usize, sr: u32)
null_test(reference: &[f32], actual: &[f32], max_lag: usize) -> Result<NullTest, String>
  // NullTest { lag: isize, correlation: f64, overlap: usize, residual_dbfs: f64, residual_db: f64 }
assert_no_alloc<T>(f: impl FnOnce() -> T) -> T            // feature alloc-check (default)
// signal::   (all sr: u32, secs: f64)
frames(sr, secs) -> usize;  sine(sr, secs, freq: f64, amp: f32) -> Vec<f32>;  log_chirp(sr, secs, f0, f1, amp)
click_positions(sr, secs, period: f64) -> Vec<usize>;  click_track(sr, secs, period, amp) -> Vec<f32>;  stereo_pattern(sr, secs) -> Vec<f32>
interleave(channels: &[&[f32]]) -> Vec<f32>;  channel(interleaved: &[f32], channels: usize, ch: usize) -> Vec<f32>
// measure::  pitch_hz(x, sr) -> f64 (panics if < 1024 frames); rms_dbfs(x) -> f64; cents(freq, reference) -> f64; stretched_frames(input_frames: usize, speed: f64) -> usize
// clicks::ClickDetector / onset::OnsetDetector: Default + find(&self, x, sr)
// rt::  count_allocs<T>(f) -> (T, u32);  permit_alloc<T>(f) -> T;  assert_no_alloc<T>(f) -> T
// fixtures:: SAMPLE_RATE=48_000, CHANNELS=2, FRAMES=480_000, fixtures_dir() -> PathBuf, reference_signal() -> Vec<f32>,
//   RECIPES, REFERENCE, generate(dir, name) -> Result<PathBuf, FixtureError>, generate_all(dir)
```
Fixture names: `ref` (f32 WAV), `wav16 wav24 flac aiff alac mp3_vbr vorbis vorbis_mka opus opus_webm aac_lc he_aac short_wav mp3_noxing_ffdec video_aac broken` (see `fixtures::RECIPES` for the authoritative list).

## Invariants and contracts
- `fixture()` returns `Option<PathBuf>`: `None` when ffmpeg/fdkaac is not on PATH (prints why); tests must `let Some(p) = fixture(..) else { return };`. `SLOWDOWN_REQUIRE_FIXTURES=1` (CI) panics instead. Unknown name or failing tool panics. Generated lazily into `$SLOWDOWN_FIXTURES`, else `$CARGO_TARGET_DIR/fixtures`, else `<workspace>/target/fixtures`.
- `testkit::rt` is a malloc hook: on Linux/glibc it interposes the C `malloc` family (so librubberband's C++ `new` is counted). DO NOT add another global allocator or define those symbols in any test binary that links testkit (`alloc-check` is a default feature and installs it in every binary that links testkit).
- The counter is PER THREAD: run the real-time section on the test's own thread; other threads are not seen. A hook that isn't linked fails loudly on first use.
- `assert_no_alloc` fails on any alloc OR free in the closure; wrap setup in `permit_alloc`. The closure's result is dropped outside the count.
- `null_test` aligns lag only; it does not compensate gain/polarity. Use a broadband reference (chirp, clicks, `stereo_pattern`), not a pure tone. Errors if overlap < 90% of the longer signal.
- `pitch_hz` measures ONE tone only (loudest partial).

## Gotchas
- Offline stretch output length should be `stretched_frames(n, speed)` = round(n/speed); compare with `assert_duration`.
- Assertions are `#[track_caller]`; they panic with a diagnostic listing, so no custom messages needed.
- Prefer generated signals over committed audio (CLAUDE.md rule 6).

## Typical use (from `crates/dsp/tests/no_alloc.rs`)
```rust
use slowdown_testkit::rt::count_allocs as count;
let mut s = RubberBand::new(cfg, RubberBandEngine::R3Finer)?;
warm_up(&mut s);                                   // allocates, off the RT section
let (produced, allocs) = count(|| rt_loop(&mut s, &input, &mut out, |_| None));
assert_eq!(allocs, 0);
// signals: let x = slowdown_testkit::signal::sine(48_000, 1.0, 440.0, 0.5);
```
