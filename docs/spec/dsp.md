# DSP: EQ, limiter, processing order

Behaviour of the effects. Live playback and export run the same chain and MUST give the same result (`SPEC-EXP-001`).

## Processing order

### SPEC-DSP-001 [MVP] Fixed processing order
The audio passes through these stages in this order:

1. decode (encoder delay removed)
2. [M5] stem mixer
3. loop / transport reader (A-B wrap crossfade, pre-roll, gap)
4. [v1] channel matrix (balance and channel mode, `playback.md`)
5. time-stretch and pitch shift
6. [v1] EQ (preamp, then bands)
7. count-in clicks are mixed in here
8. volume
9. [MVP] limiter (when switched off in settings: a hard clamp to ±1.0)
10. output (resampled to the device rate if needed)

Criteria:
- AC1: an EQ boost at 1 kHz with pitch +3 st boosts 1 kHz in the *output* (the EQ follows the pitch shift).
- AC2: EQ and volume changes are heard within 50 ms even in `best` quality (they come after the stretcher).
- AC3: the waveform display shows the decoded source, not the processed output.

*Informative:* the channel matrix comes before the stretcher because a mono result halves stretcher CPU.

### SPEC-DSP-002 [MVP] Smooth parameter changes
Every effect parameter change is ramped (≤ 20 ms) or crossfaded.
- AC1: sweeping any EQ band from −12 to +12 dB in 100 ms on a sine produces no click (click detector).
- AC2: no allocation, lock or blocking call happens in the audio path when a parameter changes (checked with the allocation trap in tests).

## Graphic EQ

### SPEC-DSP-010 [v1] 10-band graphic EQ
- AC1: bands at the ISO octave centres 31.5, 63, 125, 250, 500, 1k, 2k, 4k, 8k and 16k Hz.
- AC2: the 31.5 Hz band is a low shelf and the 16 kHz band a high shelf; the other eight are peaking filters with one-octave bandwidth (Q ≈ 1.41).
- AC3: each band −12…+12 dB in 0.5 dB steps, default 0.
- AC4: preamp −12…+6 dB in 0.5 dB steps, default 0, applied before the bands.
- AC5: one peaking band at +6 dB, others at 0: gain at the band centre is +6 dB ±0.5 dB; one octave away it is less than +3 dB.
- AC6: the 31.5 Hz shelf at +6 dB: gain at 15 Hz ≥ +5 dB and at 250 Hz ≤ +0.5 dB. The 16 kHz shelf mirrors this.
- AC7: works at sample rates 44.1–192 kHz; bands above 0.45 × sample rate are disabled.

### SPEC-DSP-011 [v1] EQ bypass and neutrality
- AC1: bypass skips the EQ entirely; the output then matches EQ-less processing within −120 dBFS.
- AC2: all bands and preamp at 0 dB is treated as bypass.
- AC3: bypass is one toggle and keeps the band values.

### SPEC-DSP-012 [v1] EQ presets
- AC1: built-in presets (dB per band, 31.5 Hz → 16 kHz):
  - Flat: all 0.
  - Bass boost: +6, +6, +4, +2, 0, 0, 0, 0, 0, 0.
  - Bass cut (play the bass line yourself): −12, −12, −9, −6, −2, 0, 0, 0, 0, 0.
  - Guitar presence: 0, 0, −2, 0, 0, +2, +4, +4, +1, 0.
  - Vocal cut: 0, 0, 0, 0, −3, −6, −6, −3, 0, 0.
  - Bass focus: +3, +6, +6, +3, −3, −6, −6, −6, −6, −6; preamp −6.
- AC2: user presets: 10 numbered slots plus any number of named presets, stored in the config (shared by GUI and CLI).
- AC3: [v1] "auto preamp" option: preamp = −0.5 × the largest positive band gain.
- AC4: the CLI also accepts a list `"freq:gain,…"`, applied to the nearest band (`cli.md`).

### SPEC-DSP-013 [v2] Parametric and isolate bands
One or two fully parametric bands (frequency, Q, gain), and a band-isolate mode (band-pass on one instrument range, e.g. 80–250 Hz).

## Limiter

### SPEC-DSP-030 [MVP] Output limiter
A look-ahead peak limiter sits last in the chain.
- AC1: ceiling −1 dBFS (sample peak). A full-scale sine with +12 dB EQ and +12 dB volume never exceeds −1 dBFS at the output.
- AC2: a signal whose peaks stay below −1 dBFS passes unchanged (gain reduction 0, null within −120 dBFS after latency alignment).
- AC3: look-ahead ≤ 5 ms, release 50–200 ms. Its latency is included in position reporting (`SPEC-PLAY-012`).
- AC4: the GUI shows gain reduction, and a clip indicator lights when the limiter reduces gain by more than 6 dB.
- AC5: the limiter can be turned off in settings (then the hard clamp applies).
- AC6: export uses the same limiter.

### SPEC-DSP-031 [MVP] MVP output safety
With the limiter switched off, output samples are clamped to ±1.0 instead.

## Later

### SPEC-DSP-040 [v1] Loudness normalisation
Optional per-song gain so songs play at about −16 LUFS, measured during the waveform scan (EBU R128). Off by default.

### SPEC-DSP-041 [v2] Stem separation and mixer (milestone M5, before 1.0)
Offline separation into **four stems: vocals, drums, bass, other** (the default model is htdemucs; htdemucs_ft is the slower best-quality option, owner 2026-12-07), run as a background job and cached per song. Each stem has mute, solo and gain, and the mix feeds the normal chain (speed, pitch, loops, EQ). The model is downloaded on demand, never bundled. Design: `docs/research/stems.md`. Acceptance criteria (owner, 2026-12-05):

- AC1: separation returns a **list of named stems** (four for htdemucs and htdemucs_ft), each at
  the source's rate and length, sample-aligned with it (encoder delay removed). No code assumes a
  count: tested with a fake separator of 3 and 5 stems.
- AC2: separation is a background job: progress at least once a second, cancel takes effect within
  1 s and leaves no partial cache; playback keeps running during it without xruns.
- AC3: stems are cached as FLAC under `$XDG_CACHE_HOME/lento/stems/<fast_id>/<model>/`, a re-split
  stem under its parent's directory. Reopening a song uses the cache; a missing or unreadable file
  re-splits that song.
- AC4: each stem has gain (−∞ to +6 dB), mute and solo. Any solo plays only the soloed stems;
  mute applies otherwise. Changes ramp over ≥ 10 ms with no click (SPEC-DSP-002 detector).
- AC5: the neutral mix (all 0 dB, none muted) equals the sum of the stems within −90 dBFS. The mix
  feeds the normal chain (speed, pitch, loops, EQ) with one stretcher; stems are held as 16-bit.
- AC6: export with a stem mix equals live playback (the SPEC-EXP-001 AC1 test with a stem mix).
- AC7: the per-song mix and named presets are saved in the session; built-ins: no bass, bass
  only, no drums, drums + bass.
- AC8: models are downloaded on demand into `$XDG_DATA_HOME/lento/models/`, checked by SHA-256,
  never bundled; no network or a bad checksum gives a clear error, never a crash.
- AC9 (CLI): `lento stems split FILE [--model M] [--backend onnx|demucs|audio-separator]` and
  `render --stems "NAME=GAIN,..."` (GAIN in dB like `-6dB`, or `off`).
- AC10 (GUI): a "Split stems" action with progress and cancel; a mixer strip with a fader, M and S
  per stem, built from the stem list.


Sources: `docs/research/t2-a3-dsp-chain.md` (§1–§4, §7), `docs/research/t1-a1-feature-inventory.md` (§2), `docs/research/t1-a3-stories-scope.md` (S12, S13, S20), `docs/research/t4-a1-gui-ux.md` (EQ & Mix tab), `PLAN.md` (§2 DSP order, M4); RBJ Audio EQ Cookbook (https://www.w3.org/TR/audio-eq-cookbook/); ITU-R BS.1770 / EBU R128 (https://tech.ebu.ch/publications/r128).
