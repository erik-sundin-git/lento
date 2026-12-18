<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# M7-05: BPM, beat, downbeat and key detection (2026-12-18)

Decision input: M7 D3 (own pure-Rust implementation, algorithms from papers only, ONNX model later if accuracy falls short) and D4 (background analysis on open, cached per song, never overwrites a user grid). Research only: no code and no new dependency. Accuracy and CPU figures are estimates from the literature and from our own FFT sizes; M7-06 must measure them (section 3).

Clean room for the future non-GPL mobile build: implement from the papers below. Do not read or copy the source of GPL analysis libraries (aubio, QM-DSP, libKeyFinder, madmom code); weights under non-commercial licences are unusable too.

## 1. Algorithms

All stages work on a mono mix at a fixed analysis rate (22.05 kHz after `dsp::resample::resample`), so cost does not depend on the file's rate.

### 1.1 Onset strength envelope
- **Spectral flux** (Bello et al., "A Tutorial on Onset Detection in Music Signals", IEEE TSAP 2005, https://ieeexplore.ieee.org/document/1495485; Dixon, "Onset Detection Revisited", DAFx 2006, https://www.dafx.de/paper-archive/2006/papers/p_133.pdf).
- Recipe: STFT (Hann, 1024 samples = 46 ms, hop 256 = 11.6 ms at 22.05 kHz), log-compress magnitudes `log(1 + 100|X|)`, half-wave rectified frame difference summed over bins (optionally over about 40 mel bands as in Ellis 2007 below, more robust than linear bins), subtract a moving median or mean, normalise. Superflux (Boeck and Widmer, DAFx 2013, https://www.dafx.de/paper-archive/2013/papers/09.dafx2013_submission_12.pdf) adds a maximum filter over frequency and a lag of 2 frames; it suppresses vibrato and is a cheap gain for non-percussive music.
- Complexity: O(N log W) per audio second for FFT size W. About 86 frames per second, one real 1024-point FFT each: roughly 10 ms CPU per audio-minute (estimate), under 0.1 percent of real time.
- Weaknesses: soft onsets (bowed strings, pads) give a flat envelope; dense polyphony and reverb smear onsets; strong bass or vocal vibrato adds false peaks (Superflux helps).

### 1.2 Tempo estimation
- **Autocorrelation of the onset envelope with a log-lag (perceptual) prior** (Ellis, "Beat Tracking by Dynamic Programming", J. New Music Research 2007, https://www.ee.columbia.edu/~dpwe/pubs/Ellis07-beattrack.pdf: Gaussian weighting on log2 of the period around 120 BPM, width about 1.4 octaves). Simple and robust.
- **Tempogram** (Grosche and Mueller, "Extracting Predominant Local Pulse Information from Music Recordings", IEEE TASLP 2011, https://ieeexplore.ieee.org/document/5694056): short-time Fourier or autocorrelation transform of the envelope gives tempo versus time. Needed for a tempo curve and to detect tempo changes; one small FFT per second of audio.
- **Comb-filter bank** (Scheirer, JASA 1998, https://doi.org/10.1121/1.421129; Klapuri et al., IEEE TSALP 2006, https://ieeexplore.ieee.org/document/1561881): similar accuracy, more state; no advantage offline.
- Whole-song tempo: peak of the whole-envelope autocorrelation or the tempogram mean, folded into 70..180 BPM unless a 2x or 0.5x peak is clearly stronger. Percival and Tzanetakis, "Streamlined Tempo Estimation Based on Autocorrelation and Cross-correlation With Pulses", IEEE TASLP 2014 (https://ieeexplore.ieee.org/document/6879291), gives a simple ratio-based octave disambiguation.
- Complexity: O(L log L) for L = 5200 frames per minute; about 1 ms per audio-minute.
- Weaknesses: octave errors (half or double time) dominate failures, and annotators themselves disagree by 2x or 3/2 on many songs; rubato and ramps blur the peak; ambient material has none.
- Literature accuracy (autocorrelation or comb methods on ISMIR 2004, Ballroom, GTzan style sets, from memory of the cited papers, to be re-measured): Accuracy1 (within 4 percent) about 70..85 percent, Accuracy2 (octave errors allowed) about 85..92 percent on rhythmic music; lower on classical, jazz and acoustic.

### 1.3 Beat tracking
- **Dynamic-programming beat tracker** (Ellis 2007, URL above). Cost `C = sum onset(t_i) - alpha * sum F(t_i - t_{i-1}, tau)`, `F = -(log(delta/tau))^2`, solved by DP over frames with backtracking from the best final frame. Alpha (tightness, about 400 for envelopes normalised as in the paper) trades obeying the global tempo against following the audio. Takes the global tempo from 1.2 as input.
- Complexity: O(L * window), window about 2 tau frames: under 1 M operations per audio-minute, below 1 ms.
- Variants: Davies and Plumbley, "Context-dependent beat tracking of musical audio", IEEE TASLP 2007 (https://ieeexplore.ieee.org/document/4100694) for tempo changes; Boeck, Krebs and Widmer, ISMIR 2014 (https://archives.ismir.net/ismir2014/paper/000158.pdf) and Krebs et al., ISMIR 2015 (https://archives.ismir.net/ismir2015/paper/000196.pdf) are the classical DBN references but run on a neural activation, not plain flux.
- After DP: snap each beat to the local envelope maximum within +-20 ms, then fit a constant-tempo line (least squares on beat times) for BPM and the first beat, because the session grid is constant BPM plus an anchor.
- Accuracy expectation (flux plus DP, no network): beat F-measure (+-70 ms) about 0.65..0.80 on pop, rock and dance with drums; about 0.4..0.6 on jazz, classical and singer-songwriter material (range reported around Ellis 2007 and the pre-neural MIREX results; networks reach 0.85..0.95).
- Weaknesses: tempo changes and rubato (one tau cannot follow them; lower alpha follows but jitters); swing (the off-beat triplet pulls the phase); no drums or soft attacks; silent or faded intros; locking to the off-beat (half-beat phase error counts as wrong in F although the tempo is right).

### 1.4 Downbeat and meter without a neural net
- Beat-synchronous features per beat: low-band onset strength (kick, below about 200 Hz), chroma or spectral change between consecutive beats (harmony changes at bar lines), energy. Score each of the m phases (m = 3 or 4; also test 2 and 6) by the mean feature at beats `phase + k*m` relative to all beats. Davies and Plumbley, "A Spectral Difference Approach to Downbeat Extraction in Musical Audio", EUSIPCO 2006 (https://www.eurasip.org/Proceedings/Eusipco/Eusipco2006/papers/1568981899.pdf) does this with spectral difference; Papadopoulos and Peeters, "Joint estimation of chords and downbeats from an audio signal", IEEE TASLP 2011 (https://ieeexplore.ieee.org/document/5514397) adds chords.
- Meter: compare beat-synchronous self-similarity at lags of 3 and 4 beats (Gouyon and Herrera, "Determination of the meter of musical audio signals: seeking recurrences in beat segment descriptors", AES 2003). Default to 4 on ties.
- Complexity: negligible (beats * m); the chroma is shared with key detection.
- Accuracy expectation: downbeat F about 0.5..0.7 on 4/4 pop and rock when beats are right; poor for 3/4 vs 6/8 and odd meters. This is the weakest stage: present the downbeat as a suggestion, with "set downbeat here" as the one-tap fix (the grid already has a manual downbeat).

### 1.5 Key detection
- **Chroma**: STFT with a long window (8192 samples at 22.05 kHz = 370 ms, hop 4096), bins from 55 Hz to about 2 kHz mapped to 12 pitch classes after a tuning estimate (peak histogram of fractional semitone positions, +-50 cents), log compression, time median, song average. References: Mueller and Ewert, "Chroma Toolbox", ISMIR 2011 (https://archives.ismir.net/ismir2011/paper/000100.pdf); Gomez, "Tonal Description of Polyphonic Audio for Music Content Processing", INFORMS J. Computing 2006 (HPCP).
- **Template matching**: correlate mean chroma with 24 rotated profiles, take the maximum. Profiles: Krumhansl and Kessler (Krumhansl, *Cognitive Foundations of Musical Pitch*, Oxford 1990), Temperley (Music Perception 1999, https://doi.org/10.2307/40285402; *Music and Probability*, MIT Press 2007), or the Faraldo et al. profiles for electronic music (ECIR 2016, https://doi.org/10.1007/978-3-319-30671-1_23). They are small constant tables; write them from the publications, never from a library.
- Complexity: about 5.4 FFTs of 8192 per second: well under 10 ms CPU per audio-minute, plus a trivial 24x12 correlation.
- Accuracy expectation: 60..75 percent exact on pop and classical; about 85 percent when relative major/minor and perfect-fifth confusions count as near misses (MIREX weighted score about 0.7..0.8).
- Weaknesses: modulations (report one global key plus a confidence; per-section keys are out of scope); modal and blues material; percussion-heavy music (add harmonic emphasis); detuned recordings (tuning correction handles +-50 cents); flat chroma gives low confidence.

### 1.6 Cost summary
For a 4-minute song on one core: resample to 22.05 kHz is the dominant part (estimated 40..80 ms), both STFTs about 50 ms, tempo, DP, downbeat and key under 5 ms. **Expected total about 0.1..0.3 s per song**, far below real time, so a background thread on open is fine. Decoding is far more expensive and is already done by the player; M7-06 should take decoded PCM, not decode again.

## 2. FFT crates

Already in `Cargo.lock`: `rustfft` 6.4.1 (direct dependency of `lento-dsp` and `lento-render`), `realfft` 3.5.1 (direct dependency of `lento-testkit`), `num-complex` 0.4.6, `primal-check`. `rustfft` and `realfft` are MIT OR Apache-2.0, which suits both GPL and a later closed mobile build; both are pure Rust with SIMD on stable.

**Recommendation: `rustfft` (already used by `dsp`, same version), and `realfft` for real input (half the cost) if M7-06 wants it: it is already in the lock file, so moving it from a dev to a normal dependency adds no package; the PR must say so and the leader decides whether that needs the ADR.** Other permissive crates exist (list only, none to be added): `microfft` (fixed sizes, no_std), `aus`, `spectrum-analyzer`. All are unnecessary.

## 3. Test set and metrics

`lento-testkit` (`crates/testkit/src/fixtures.rs`) generates signals in code, and `docs/dev/architecture.md` says to prefer that. I found no committed real-song fixtures manifest in the tree (only generated recipes and `docs/legal/MODELS.md` for models), so real songs need a decision: commit 10..15 CC0 or CC-BY excerpts (30 s, hand-annotated truth JSON, provenance and licence per file in a new manifest, rule 6), or keep the real-song check as a manual script outside CI. Public datasets with annotations (Ballroom, GTZAN, GiantSteps, SMC) mostly carry audio under unclear or restricted licences: use them only locally for the owner's measurements, never commit them.

### 3.1 Generated signals (CI, deterministic)
| Signal | Truth | Pass |
|---|---|---|
| Click track 60, 90, 120, 140, 174 BPM, 4/4, first click at 0.37 s, accented downbeat | BPM, beats, downbeat | BPM within 1 percent, beat F >= 0.95, downbeat right |
| Drum-like pattern (kick 1 and 3, snare 2 and 4, hats on 8ths) | same | BPM within 2 percent, no octave error |
| 3/4 and 6/8 clicks | meter | right on clean accents |
| Swing (second 8th delayed to 2/3 of the beat) | beats | F >= 0.9 |
| Tempo ramp 100 to 120 BPM over 30 s | tempo curve | median error under 4 percent; beat F reported, not asserted at first |
| Silence, white noise, pure sine | none | no panic, `tempo == None` on silence, low confidence |
| Triad cycles (with harmonics) in all 24 keys, detuned +-30 cents | key | all 24 right |
| The same with noise (SNR 10 dB) | key | at least 20 of 24 exact, the rest relative or fifth near misses |
Generated signals test the code, not real-world accuracy.

### 3.2 Metrics
- **Beat F-measure**, +-70 ms, first 5 s ignored (MIREX; Davies, Degara and Plumbley, "Evaluation Methods for Musical Audio Beat Tracking Algorithms", QMUL C4DM-TR-09-06, 2009, https://www.eecs.qmul.ac.uk/~markp/2009/DaviesDegaraPlumbley09-evaluation-tr.pdf); also CMLt/AMLt for tempo-change tracks. `mir_eval` (MIT, Python, https://github.com/mir-evaluation/mir_eval) is the reference implementation: use it offline for cross-checking our own small Rust metric code in tests, not as a dependency.
- **BPM**: Accuracy1 (within 4 percent), Accuracy2 (also x2, x1/2, x3, x1/3), and counts per octave-error type, to tune the prior.
- **Downbeat**: F at +-70 ms, and the share of songs with the right bar phase.
- **Key**: exact; MIREX weights (1.0 exact, 0.5 fifth, 0.3 relative, 0.2 parallel); relative and fifth confusions reported separately.
- Proposed pass bar for M7-06 on the real-song set: BPM Accuracy2 >= 85 percent, Accuracy1 >= 70 percent, beat F >= 0.65, downbeat F >= 0.5, key weighted >= 0.65. Missing beat F or downbeat on pop and rock triggers section 5.

## 4. Design proposal: the `analysis` crate

Pure, no I/O, no threads, no logging, like `dsp`. It allocates freely and is never called from a real-time thread. Depends on `types` and `rustfft`/`realfft` only, not on `session` (the caller stores the result). Offline: the input is the decoded PCM of the song.

```rust
pub const ALGO_VERSION: u32 = 1;            // bump on any change that can alter results

pub struct Config { pub bpm_min: f32 /*60*/, pub bpm_max: f32 /*200*/,
                    pub detect_key: bool, pub detect_meter: bool }

pub struct Analysis {
    pub algo_version: u32,
    pub tempo: Option<Tempo>,           // None: no usable pulse
    pub beats: Vec<Time>,               // seconds of the original song (rule 4)
    pub downbeat: Option<Time>,
    pub beats_per_bar: Option<u8>,      // 2, 3, 4, 6
    pub key: Option<Key>,
}
pub struct Tempo { pub bpm: f64, pub confidence: f32, pub alt: Option<f64> /*octave candidate*/,
                   pub curve: Vec<(Time, f32)> /*local tempo, one per ~5 s*/ }
pub struct Key { pub tonic: u8 /*0=C*/, pub minor: bool, pub confidence: f32, pub tuning_cents: f32 }

pub fn analyze(pcm: &[f32], channels: u16, rate: u32, cfg: &Config,
               progress: &mut dyn FnMut(f32) -> bool /*false = cancel*/) -> Option<Analysis>;
impl Analysis { pub fn to_grid(&self) -> Option<TempoGrid>; }   // via TempoGrid::new
```
- Stages are public pure functions for tests: `onset_envelope`, `tempo`, `track_beats`, `downbeat`, `chroma`, `key`.
- The progress/cancel callback lets a worker thread (owned by `engine` or `control`, not by this crate) cancel when the song is closed (D4).
- Memory: a 10-minute song at 22.05 kHz mono is about 53 MB of f32; the STFTs stream frame by frame. M7-06 may take a chunk source instead of a slice if the engine does not hold the whole PCM.
- `to_grid` builds `TempoGrid::new(bpm, downbeat, beats_per_bar)` (clamped as usual); the downbeat falls back to the first beat. A tempo ramp gives one constant BPM now; the curve is kept for a later view.

### 4.1 Cache
- Per song, keyed by the existing song identity (`fast_id`, same key as the session), stored in the session store directory as `analysis/<key>.json`, written with the same atomic helper by `session` or `control` (the `analysis` crate does no I/O).
- Content: the `Analysis`, plus `duration_s` and `rate` of the decode (detects a different decode) and a hash of `Config`.
- **Validity**: usable only if `algo_version == ALGO_VERSION`, content key, duration and config hash match. Otherwise it is re-analysed silently in the background on the next open and replaced, so a better algorithm only bumps the constant; nothing is migrated. A file with a newer `algo_version` (older build opened it) is ignored, not deleted.
- Size: about 6 KB of JSON for 480 beats; beats rounded to milliseconds.

### 4.2 Grid source in the session (additive)
The grid is stored as `TempoGrid { bpm, downbeat_s, beats_per_bar, snap, .. }` (`crates/session/src/model.rs`), with flattened `extra` for unknown fields and `CURRENT_VERSION = 1` frozen (`crates/session/tests/v1_freeze`). Add two optional fields to that struct; absent means manual:
```json
"tempo": { "bpm": 128.0, "downbeat_s": 0.37, "beats_per_bar": 4, "snap": true,
           "source": "auto", "auto_algo": 1 }
```
- `source`: `"manual"` (default and when absent) or `"auto"`; `auto_algo` is the `ALGO_VERSION` that produced it. Both `Option` with `skip_serializing_if`, so existing files round-trip unchanged and older builds keep them in `extra`.
- D4 rules: an analysis result is applied only if the session has no grid, or `source == "auto"` with an older `auto_algo`. Any user edit of BPM, downbeat or beats per bar (tap tempo, set downbeat, typing) sets `source = "manual"` and analysis never touches it again. A "use detected grid" action is the only way back to auto.
- The result stays in the cache even when the grid is manual, so the UI can show "detected: 128 BPM, A minor" and offer it without overwriting.
- Key is shown from the cache only; it is not part of the grid and does not affect playback.
- `control` gets actions (apply detected grid, re-analyse) and a `View` field for the pending result; no toolkit types.

## 5. Optional later: ONNX beat model (only if section 3.2 is missed)
Runs through the existing `ort` path (`load-dynamic`, `crates/stems`, ADR 0008): no new native library on desktop; mobile needs its own runtime decision.
- **Beat This!** (Foscarin, Schlueter, Widmer, ISMIR 2024, https://arxiv.org/abs/2407.21658; https://github.com/CPJKU/beat_this): beats and downbeats without DBN post-processing. README (checked 2026-12-18): code and published weights MIT; checkpoints about 78 MB (full) and about 8 MB (`small`); PyTorch only. Unknowns: no ONNX export is shipped (we would export once and pin it, like the stems model); the README warns that some training files are copyrighted or under limited Creative Commons licences, so it is unresolved whether the weights are free of encumbrance (owner decision, entry in `docs/legal/MODELS.md`); we would write the log-mel front end ourselves from the paper's settings (to be verified there).
- **madmom** (Boeck et al., ACM MM 2016, https://arxiv.org/abs/1605.07008; https://github.com/CPJKU/madmom): code BSD, but models and data CC BY-NC-SA 4.0 (commercial use needs the authors' permission). Not usable.
- **TCN beat tracker** (Davies and Boeck, EUSIPCO 2019, https://ieeexplore.ieee.org/document/8902578) and other published models: weights live in research repositories, licences unknown: check before use. Training our own on CC-licensed data is a long job.
- A model only replaces stages 1.1 to 1.4 (activation function, then DP or DBN picks beats). The API above stays; bump `ALGO_VERSION` and the cache invalidates itself.

## 6. Recommendation and open questions
Implement 1.1 (log-mel flux, Superflux filter), 1.2 (autocorrelation with log-lag prior, octave handling), 1.3 (Ellis DP plus constant-tempo fit), 1.4 (beat-synchronous low-band and spectral-difference downbeat, meter 3 or 4), 1.5 (tuned chroma, Temperley or Krumhansl profiles, 24-key match with confidence) on `rustfft`/`realfft`. Expected: BPM about 85 percent octave-tolerant, beat F about 0.7 on drum-based music, downbeat F about 0.5..0.6, key about 70 percent weighted. Show everything as editable suggestions with confidence.

Open questions:
1. Real-song test set: commit 10..15 CC0/CC-BY excerpts with annotations and a manifest, or generated signals in CI plus a manual real-song script?
2. `realfft` as a normal dependency of `analysis` (same package, already locked) without an ADR, or `rustfft` alone?
3. Accept the pass bar in 3.2 and "ONNX later when missed"?
4. Cache location (next to the session store, proposed) and whether the engine can hand decoded PCM to the analysis worker without a second decode.
5. Constant-BPM grid now with the tempo curve cached for a later variable grid: enough for M7?
