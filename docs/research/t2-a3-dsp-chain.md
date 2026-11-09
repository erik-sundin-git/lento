# T2-A3: Secondary DSP chain and analysis features

Scope: EQ, karaoke/center removal, ML stems, channel ops, volume/limiter, waveform overview, tempo/key/bar analysis. Facts about ASD's internals are not used (clean room). Behaviour targets come from public descriptions only. Library license claims are from memory and need re-checking before adoption (marked [verify] where uncertain).

## 1. Full DSP chain order (recommended)

```
decode (libsndfile/FFmpeg/minimp3) -> float32 planar, native rate
  -> [optional] stem mixer (ML stems, offline-precomputed; per-stem gain/mute)
  -> loop/transport reader (A-B loop, crossfade at loop seam ~5-10 ms)
  -> center-channel removal / karaoke   (needs original L/R phase relationship)
  -> channel matrix (L / R / mono / swap / invert)   (2x2 gain matrix)
  -> time-stretch + pitch shift (Rubber Band, channels-together mode)
  -> graphic EQ (biquad cascade, per channel)
  -> master volume (smoothed)
  -> lookahead peak limiter (ceiling -1 dBFS)
  -> output resampler if device rate != engine rate -> audio device
  (taps: output level meter after limiter; waveform overview built from decoded source, not the chain)
```

Why this order:
- **Karaoke before the stretcher.** Center cancellation depends on sample-exact L/R coherence. A phase vocoder can change inter-channel phase unless channels are processed jointly (Rubber Band `OptionChannelsTogether` helps but does not guarantee it). Cancelling first is robust and cheap.
- **Channel matrix before the stretcher.** When the result is mono (L only, R only, mono), the stretcher runs one channel instead of two, halving the most expensive stage. It also has to come after karaoke: "L only" must not destroy the L-R signal that karaoke needs.
- **EQ after stretch/pitch.** The band frequencies then mean what the user hears (with pitch shifted +3 semitones, a 1 kHz band boost still lands at 1 kHz output). Parameter changes are heard at once instead of after the stretcher's latency (often 50-100+ ms). Cost per second of real time is the same either way.
- **Limiter last.** It catches every gain source: EQ boosts, the +6 dB worst case of mono summing out-of-phase content, stretcher transient overshoot, and volume above 0 dB.

All parameter changes go through lock-free atomics or an SPSC queue to the audio thread, with per-block linear ramps (or one-pole smoothing) to avoid zipper noise.

## 2. Graphic EQ (MVP)

- **Filters:** RBJ "Audio EQ Cookbook" biquads (the formulas are freely usable; we write our own ~150-line implementation, no dependency). Peaking filters for middle bands; low-shelf / high-shelf for the outer two bands (more musical than peaks at 31 Hz / 16 kHz).
- **Structure:** Transposed Direct Form II in float32 (or float64 state for bands under 100 Hz at 96 kHz, where coefficient sensitivity matters). Coefficients are recomputed on the control thread and swapped in with a short crossfade, or interpolated per sample over one block.
- **Band layout (proposal):** 10-band ISO octave: 31.5, 63, 125, 250, 500, 1k, 2k, 4k, 8k, 16k Hz. Q of about 1.41 for peaks (one-octave bandwidth), shelf slope S=1. Optionally offer a 5-band "simple" preset view (bass/low-mid/mid/high-mid/treble) mapped onto the same engine. Use a constant-Q design ("proportional Q") so neighbouring bands sum smoothly. The phase-response/sum ripple of plain RBJ peaks at ±12 dB is acceptable for a practice tool.
- **Gain range:** ±12 dB per band, 0.5 dB steps; a master "preamp" -12..+6 dB. Musician presets: "bass boost", "bass cut (practice bass line)", "guitar presence (2-4k)", "vocal cut".
- **Practice-specific extras (later):** a "band isolate" mode (bandpass on one instrument range, e.g. 80-250 Hz for bass), and 1-2 fully parametric bands (freq/Q/gain) for notch-out of an instrument.
- **Auto gain:** Optional "auto preamp" = -(max positive band gain × 0.5) to cut how hard the limiter works.
- Bypass is a true bypass (skip processing), and all gains at 0 also skip.

## 3. Karaoke / center-channel removal

### 3a. Classic L-R (MVP, trivial)
`out = (L - R) * g` duplicated to both channels (g = 0.5..0.707).
Weaknesses: removes **everything** panned center (bass, kick, snare, often lead guitar solos too). Output is mono. Stereo reverb/delay on the vocal remains as a "ghost". Fails completely on mono or near-mono recordings (silence). Fails on vocals that are double-tracked and panned wide. Level drops, so make-up gain is needed.

### 3b. Band-limited center cancellation (MVP+, recommended default)
Split with a Linkwitz-Riley 4th-order crossover (two cascaded Butterworth biquads, sums flat):
- Low band (< ~150 Hz, user-adjustable 80-300): keep as original stereo (or mid M=(L+R)/2), which preserves bass and kick.
- Mid band (150 Hz - ~7 kHz): side only, S=(L-R)/2, which removes the vocal fundamental and formants.
- High band (> 7 kHz, optional): keep original to retain cymbals/air (vocal sibilance partly remains; user toggle).
Output = low + S_mid(+ high), optionally keeping stereo by outputting S to L and -S to R. Cost: 4-6 biquads. This is the classic "voice canceller with bass retention" and noticeably better than 3a.

### 3c. Spectral center extraction (later)
STFT (2048/hop 512, Hann). Per bin compute a panning/similarity index (Avendano & Jot style, `2|L·R*| / (|L|²+|R|²)` plus level ratio). Attenuate bins where the index says centered (pan ≈ 0, high coherence), only inside a user frequency range, with soft masks and temporal smoothing to limit "musical noise". Keeps the stereo image and the side content, and can also *isolate* the center ("vocal solo" mode = inverted mask). Reuse the FFT library chosen for the engine (pffft BSD-like, or KissFFT BSD; FFTW is GPL and also fine).

### 3d. ML stem separation (later, optional, offline)
Run as a background job ("Prepare stems…") and cache 4 stems (vocals/drums/bass/other) as FLAC/Opus next to the waveform cache. The engine then plays a stem mix through the normal chain. That allows "mute vocals", "solo bass" and "drums -12 dB", which matters most for a practice tool.

| Model | Code license | Weights | Size | CPU speed (approx., 4-min song, modern 8-core x86) | Notes |
|---|---|---|---|---|---|
| HTDemucs (v4) | MIT | MIT (released with repo) [verify] | ~80 MB (htdemucs); htdemucs_ft = 4×, ~320 MB | ~1-3 min (≈1.5-4× faster than real time); _ft ~4× slower | Best quality (≈9 dB SDR on MUSDB). Meta repo archived; maintained fork by original author [verify]. |
| Open-Unmix (umxhq) | MIT | MIT | ~35 MB (4 targets) | ~20-60 s | Lower quality (~6.3 dB SDR). **umxl weights are CC BY-NC-SA, so avoid them for a GPL distribution.** |
| Spleeter 2/4/5-stem | MIT | MIT | ~75 MB (2-stem) to ~200 MB | ~10-30 s | TensorFlow-only upstream; oldest, weakest quality; ONNX conversions exist in community. |

Integration options:
- **ONNX Runtime** (MIT, C/C++ API, ~10-20 MB shared lib, CPU EP default). HTDemucs does not export cleanly because of its STFT/iSTFT and complex ops. The usual workaround is to do the STFT/iSTFT in our C++ and export only the network core. Community exports exist (e.g. sevagh's demucs.onnx [verify]).
- **demucs.cpp** (sevagh, MIT [verify]): pure C++/Eigen reimplementation of HTDemucs inference, with no ONNX Runtime or Python. It is attractive for a Linux CLI, though slower than ORT.
- Ship models as a separate download (not in the main package): checksum-verified, stored under `$XDG_DATA_HOME/<app>/models/`.
- Caveat: these models were trained on MUSDB18, whose audio is research/non-commercial licensed. Weights being MIT is the project's statement. Flag this to legal/licensing team, but it does not block a GPL hobby/open-source release.
- Memory: HTDemucs peaks at ~2-4 GB RAM on long tracks. Process in overlapping ~8-10 s segments (as upstream does) to bound it.

## 4. Channel ops, volume, limiter (MVP)

- **Channel matrix:** `[Lout;Rout] = [[a,b],[c,d]]·[L;R]`. Stereo = I; L-only = [[1,0],[1,0]]; R-only = [[0,1],[0,1]]; mono = 0.5 all (−6 dB sum, no overload; offer −3 dB "equal power" as option); swap = [[0,1],[1,0]]; invert L/R = negate a row. Phase invert + mono = poor man's karaoke (so 3a is just a preset). Changes are crossfaded over ~10 ms. Mono output also flags the stretcher to run 1 channel.
- **Volume:** −inf..+12 dB, dB-taper slider, smoothed per sample (~20 ms). Optional per-file remembered volume. Optional loudness normalisation (EBU R128 via **libebur128**, MIT) computed during waveform scan: very useful when switching songs.
- **Limiter:** own implementation (~200 lines): lookahead 1.5-5 ms, peak detection over the lookahead window (sliding max), instantaneous attack ramped over the lookahead, release 50-200 ms, ceiling −1 dBFS. True-peak (4× oversampled detection) is optional later. Adds a few ms of latency (report it to the transport for position display). Add a gain-reduction meter and a "clip" indicator in the GUI. Alternative fallback is a tanh soft clipper above −3 dBFS, which has zero latency but distorts. Libraries if preferred: none needed; avoid pulling LSP/x42 plugins for this.

## 5. Waveform overview (MVP)

- Generated in a background thread during/after decode. Results stream progressively to the GUI.
- **Base level:** min/max (int16 or int8 normalised) per channel per 256 samples (~5.8 ms at 44.1k). Optionally store RMS too for a two-tone look. Optional extra: per-bin dominant band (low/mid/high energy) for coloured waveforms (later).
- **Pyramid:** each next level merges pairs (min of mins, max of maxes): 256, 512, 1k ... up to whole-file. Memory: 4-min stereo 44.1k at int8 ≈ 2×2×41k ≈ 165 KB base, ~330 KB total. The GUI picks the level with bin ≤ samples-per-pixel and reduces further on the fly. Deep zoom (< 256 spp) reads raw samples from the decoded buffer.
- **Cache:** `$XDG_CACHE_HOME/<app>/peaks/<key>.peaks`, key = SHA-1/xxHash of (file size, mtime, first+last 64 KB) plus a format version. Use a simple binary header (magic, version, rate, channels, base bin, levels) followed by data. Optionally make it compatible with BBC **audiowaveform** `.dat` (GPL-3; format documented) for interop/testing. LRU eviction at e.g. 200 MB. Store loudness, tempo/key results in the same cache record (or a sidecar JSON).

## 6. Analysis: tempo, beats, key, bar markers (later)

| Library | License | Offers | Verdict |
|---|---|---|---|
| **aubio** | GPL-3.0 | onset, tempo/beat tracking, pitch; small C lib | Good first choice for beats/BPM; fine under GPL-3. |
| **qm-dsp / QM Vamp plugins** (Queen Mary) | GPL-2.0+ | tempo tracker, **bar-and-beat tracker (downbeats)**, key detector, chromagram | Best for **bar markers**; used by Mixxx/Sonic Visualiser. Link qm-dsp directly. |
| **libKeyFinder** (Mixxx-maintained) | GPL-3.0 | key detection (24 keys), needs FFTW3 (GPL) | Good, proven key detection. |
| **Essentia** | AGPL-3.0 (or commercial) | everything incl. TensorFlow models | Too heavy, and AGPL raises the obligations for the whole binary. Avoid in core; at most an optional external tool. |
| madmom | BSD code, **models CC BY-NC-SA** | state-of-art beats/downbeats | Python and non-commercial models: avoid. |
| BTrack | GPL-3.0 | real-time beat tracker | Alternative to aubio. |

Recommendation: project license **GPL-3.0-or-later** (compatible with Rubber Band GPL-2+, aubio, libKeyFinder, qm-dsp, FFTW). Analysis runs offline on the decoded mono mix (downsampled to 22.05/11.025 kHz) in a background job and caches results.

**Auto bar markers:** take the qm bar-and-beat tracker's downbeats, or aubio beats plus a user-chosen time signature and first downbeat. The user can drag the first downbeat or a beat-grid anchor, and the BPM can be halved or doubled. Generate markers every N bars (1/2/4/8) and allow "loop next 4 bars" from the playhead. Grid snapping for A/B loop points is a cheap, high-value feature. Tempo display should show both original BPM and BPM at the current speed (BPM × speed).

**Key display:** show the detected key and the key after pitch shift (key + semitones), which helps users transposing to their instrument.

## 7. Priorities

**MVP:** channel matrix; volume with smoothing; limiter; 10-band RBJ graphic EQ (post-stretch); karaoke 3a + 3b; waveform pyramid + cache.
**v1.x:** EBU R128 normalisation; parametric/isolate EQ bands; aubio BPM and qm bar/beat markers with grid snapping; libKeyFinder key display.
**Later:** spectral center extraction (3c); ML stems via ONNX Runtime or demucs.cpp (separate model download, HTDemucs default, umxhq as small/fast option); coloured waveforms; true-peak limiter.
