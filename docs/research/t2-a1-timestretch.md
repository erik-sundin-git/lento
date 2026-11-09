# T2-A1: Time-Stretch / Pitch-Shift Engine Selection

Author: Team 2, agent 1 (DSP / Audio Engine). Written from existing knowledge of these libraries, with no live web check. Version numbers and CPU figures are indicative. Phase 1 must confirm them with our own benchmark harness (see section 6).

## 1. Background: the algorithm families

- **WSOLA / SOLA (time domain).** Cut overlapping grains, align each grain by cross-correlation, then overlap-add. It is cheap and has low latency. It works well on speech and monophonic material. On polyphonic music at extreme ratios it smears transients, doubles or "stutters" drum hits, and adds a metallic or chorus sound. SoundTouch uses this method. Pitch shift is done as resampling plus stretch.
- **Phase vocoder (frequency domain).** STFT, then a phase advance per bin, then resynthesis. It handles tonal material well. The classic weaknesses are "phasiness" or reverb-like smearing (loss of vertical phase coherence) and transient smearing. Modern fixes include phase locking (Laroche–Dolson), transient detection with phase reset, multi-resolution analysis (long windows for bass, short windows for highs), and formant envelope preservation.
- **Hybrid / multi-resolution PV.** This is the state of the art in open source (Rubber Band R3, Signalsmith, Bungee) and in commercial products (zplane élastique, Staffpad). élastique Pro is our "quality bar". It is closed and commercial, so we can't use it, but it is the reference to beat on 50%/25% drum and guitar-solo listening tests.

For a practice tool, the hard cases are: **25–50% speed on fast guitar or sax solos** (each note must stay clean, with no warble), **drums at 50%** (crisp attacks, no flams), and **pitch ±1–12 semitones while stretched** (preserve formants for vocals).

## 2. Candidate comparison

| | Rubber Band R3 ("finer") | Rubber Band R2 ("faster") | Signalsmith Stretch | Bungee (open) | SoundTouch |
|---|---|---|---|---|---|
| Method | Multi-res PV, transient-aware, formant-aware | PV with phase locking and transient handling | Multi-res-ish PV, spectral peak/tonality handling | Grain-based PV, position-driven | WSOLA + resampler |
| Quality at 50% | Excellent, closest to élastique | Good. Some phasiness on dense mixes | Very good on polyphonic material. Transients slightly softer than R3 | Good; "Pro" (commercial) better | Fair. Audible echo/flam on drums |
| Quality at 25% | Best of the open options; still some smear | Noticeable smear and phasiness | Good, a little "washy" | Fair–good | Poor (stutter) |
| Real-time | Yes (`OptionProcessRealTime`) | Yes | Yes (designed for it) | Yes (per-grain requests) | Yes |
| Latency | Higher (~100–200 ms default window; shorter-window option in recent 3.x) | ~50–100 ms | Configurable (block size); ~50–120 ms typical | Grain-based; moderate | Low (~20–100 ms) |
| CPU (relative, indicative) | High, ~3–5× R2 | Moderate | Moderate (between R2 and R3; `presetCheaper` exists) | Moderate | Very low |
| Live ratio/pitch change | Yes, smooth | Yes (use `OptionPitchHighConsistency` for smooth pitch glides) | Yes; ratio is implied per `process()` call | Yes, per grain; also reverse and scrub | Yes |
| License | **GPL-2.0-or-later** (or commercial) | same | **MIT** | **MPL-2.0** (Pro: commercial) | **LGPL-2.1** |
| Language | C++ (with C API `rubberband-c.h`) | same | Header-only C++11 | C++ | C++ (with C wrapper) |
| Rust | `rubberband` FFI crates exist (thin, varying maturity) | same | `signalsmith-stretch` crate | minimal/none (bindgen easy) | `soundtouch` crate |
| Python | `pyrubberband` (offline, wraps CLI); `pylibrb` (lib binding) | same | `python-stretch` bindings | — | `pysoundtouch` and others |
| Maintenance | Active (Breakfast Quay; v3.x → 4.x). Used in Ardour, Mixxx (keylock), and many others | same | Active (Signalsmith Audio, 2023–) | Active (Parabola Research) | Mature, slow cadence, still maintained |
| Packaging on Linux | In every distro (`librubberband-dev`) | same | Vendored header | Vendored | In every distro |

Others considered and rejected: **libsonic** (speech only), **PaulStretch** (extreme ratios only; ambient smear), **Staffpad** (good quality, but tied to Audacity and not packaged as a library), **élastique / ZTX / DIRAC** (proprietary, incompatible with GPL distribution).

## 3. Recommendation

- **Primary: Rubber Band, R3 engine (`OptionEngineFiner`), real-time mode.** It has the best open-source quality on exactly our hard cases: slow solos and drums at 50% and 25%. It also does formant preservation, and it lets us change ratio and pitch smoothly while playing. GPL is acceptable for this project. It is in every Linux distro, and it has a stable C API, which helps with Rust/Python FFI.
- **Built-in fallback within the same lib: R2 (`OptionEngineFaster`).** Offer it as an "Economy / low-latency" setting for weak CPUs (Raspberry Pi, old laptops) or when the user wants a fast response to scrubbing.
- **Secondary engine (behind the abstraction): Signalsmith Stretch.** It is MIT, header-only, has no dependencies and is easy to vendor. Quality is very good, CPU is lower than R3, and its API is simple and real-time-first. It is the hedge if Rubber Band's licensing, latency or CPU becomes a problem (for example a future permissively licensed core library, or a WASM/mobile port).
- **Optional third:** SoundTouch for "speech/podcast mode" or ultra-low CPU. Bungee is worth a prototype later for scrubbing and reverse playback, because its position-driven API fits that well. Neither is needed for v1.

## 4. Rubber Band API notes (C++ `RubberBand::RubberBandStretcher`, v3+)

**Construction**
```cpp
using RB = RubberBand::RubberBandStretcher;
RB::Options opts = RB::OptionProcessRealTime
                 | RB::OptionEngineFiner          // R3; OptionEngineFaster = R2
                 | RB::OptionFormantPreserved     // for vocals when pitch-shifting
                 | RB::OptionPitchHighConsistency // smooth live pitch changes (matters mainly for R2)
                 | RB::OptionChannelsTogether;    // better stereo image
                 // R3 + OptionWindowShort => lower latency, slightly lower quality (recent 3.x)
auto s = std::make_unique<RB>(sampleRate, channels, opts, /*timeRatio*/1.0, /*pitchScale*/1.0);
s->setMaxProcessSize(blockSize);                  // pre-allocate; avoids allocations in the processing loop
```
Engine, channel and window options are fixed at construction, so switching engine means building a new instance. Time ratio and pitch scale, plus some options such as transients/detector/formant, can be changed at runtime in real-time mode.

**Semantics**
- `setTimeRatio(r)`: r = output duration / input duration. **ASD "speed 50%" → r = 2.0; speed 25% → r = 4.0; speed 200% → 0.5.** Conversion: `r = 1.0 / speed`.
- `setPitchScale(f)`: f = 2^((semitones + cents/100)/12). ASD-style fine tuning (cents) maps directly.
- Both may be called between `process()` calls from the processing thread. The change applies after the internal pipeline delay, and R3 interpolates smoothly. Don't call them concurrently with `process()`. Pass new values through atomics and apply them at the top of each processing cycle.

**Processing loop (pull model)**
```cpp
// prime once after construction/reset:
size_t pad = s->getPreferredStartPad();   // feed this many zero frames first
size_t toDrop = s->getStartDelay();       // then discard this many output frames
while (ringHasSpace()) {
    size_t need = s->getSamplesRequired();     // input frames needed before more output appears
    if (need > 0) { readSource(buf, std::min(need, blockSize)); s->process(bufPtrs, n, /*final*/false); }
    int avail = s->available();                // -1 means finished (only after final=true)
    if (avail > 0) { size_t got = s->retrieve(outPtrs, std::min<size_t>(avail, blockSize)); /* drop toDrop, then push to ring */ }
}
```
- `getLatency()` is the older R2-era call. In v3, use `getStartDelay()` + `getPreferredStartPad()` for exact alignment.
- `reset()` clears internal state but keeps the configuration. Use it for seeks, then prime again.
- Playhead reporting: track `inputFramesConsumed`. The displayed position is `inputFramesConsumed − startDelay_in_input_frames − ringBufferFrames/timeRatio`. This keeps the waveform cursor and A-B markers honest at any speed.
- Mono/stereo only by `channels`. Process in float, non-interleaved (`float* const*`).

**Real-time safety.** After `setMaxProcessSize`, `process`/`retrieve` don't allocate under normal use. Even so, R3's per-call CPU cost is uneven (FFT frames land in bursts). **So don't run the stretcher inside the audio callback.** Run it on a dedicated worker thread that fills a lock-free SPSC ring buffer (~50–100 ms). The audio callback only copies from the ring. Parameter-change response time = engine delay + ring depth. Keep the ring small, and flush it when the user changes speed or pitch if we want an instant response.

## 5. Seamless looping (A-B)

There are two strategies:
1. **Continuous feed (recommended).** The stretcher never sees a discontinuity in its own timeline. The *source reader* wraps from B back to A, applying a short (5–20 ms) equal-power crossfade between the audio just before B and the audio just before A. The stretcher just sees a continuous input stream. The result: no reset, no re-priming gap, no click, and the loop stays sample-accurate in input time. Loop-count UI events are derived from input position plus latency compensation (see playhead formula).
2. **Reset at seek.** Call `reset()`, prime with `getPreferredStartPad()` zeros, and drop `getStartDelay()` frames. This is needed for arbitrary user seeks. It produces a short gap or transient change, so mask it with an output-side crossfade from the old ring content. A cleaner option is to run a second stretcher instance in parallel for ~one window and crossfade the two outputs. Two instances double CPU only briefly.

A loop-region change or seek uses (2). Steady looping uses (1). The source reader should pre-decode the whole file to float PCM in RAM (songs are small), so random access is free.

## 6. Abstraction layer (engine-swappable)

Keep the interface minimal, pull-based and sample-count-explicit, so it maps cleanly to Rubber Band, Signalsmith and SoundTouch:

```cpp
struct StretchParams { double speed; double semitones; double cents; bool formants; };
class ITimeStretcher {
public:
  virtual ~ITimeStretcher() = default;
  virtual void   configure(int sampleRate, int channels, int maxBlock) = 0;
  virtual void   setParams(const StretchParams&) = 0;   // processing thread only
  virtual void   reset() = 0;
  virtual size_t inputLatencyFrames()  const = 0;       // pre-roll needed (RB: startPad)
  virtual size_t outputLatencyFrames() const = 0;       // frames to discard (RB: startDelay)
  virtual size_t framesWanted() const = 0;              // RB: getSamplesRequired
  virtual void   push(const float* const* in, size_t n) = 0;
  virtual size_t pull(float* const* out, size_t maxN) = 0;
  virtual const char* name() const = 0;
};
std::unique_ptr<ITimeStretcher> makeStretcher(EngineId, Quality);
```
- **Rubber Band adapter:** maps directly.
- **Signalsmith adapter:** its native call is `process(in, inN, out, outN)`, with ratio implied by inN/outN. The adapter keeps an internal input FIFO, emits `outN = blockSize` and consumes `inN = round(outN * speed)` with fractional carry. It maps `setTransposeSemitones` and `inputLatency()`/`outputLatency()`, and uses `seek()` for priming.
- **SoundTouch adapter:** `putSamples`/`receiveSamples`, `setTempo(speed)`, `setPitchSemiTones()`. Latency is estimated from `getSetting(SETTING_INITIAL_LATENCY)`.
- A **bypass engine** (speed = 1, pitch = 0 → plain copy) avoids coloration at unity. Add a crossfade when entering or leaving bypass.
- The worker thread, ring buffer, loop reader, playhead math and latency compensation all live *above* this interface, so they are written once.
- Expose the engine choice in the GUI/CLI (`--engine rb3|rb2|signalsmith|soundtouch`). Ship a `asd-bench` CLI subcommand that renders a fixed test corpus (drum loop, distorted guitar solo, solo sax, vocal, full mix) at 25/50/75/150/200% with ±3 st. It should log realtime factor (CPU) and support ABX listening. This settles the indicative numbers above on our real hardware.

## 7. Risks

- R3 latency (~0.1–0.2 s) makes the speed slider feel slow to respond. Mitigations: R2/short-window mode while dragging, then switch back, or accept it (ASD itself isn't instant).
- GPL is transitive: the whole app is GPL. That's fine per the brief. Keeping Signalsmith (MIT) as a supported engine preserves a permissive path.
- Rust FFI crates for Rubber Band are thin. If the core is Rust, bind the C API ourselves with `bindgen` (small surface: ~15 functions).
