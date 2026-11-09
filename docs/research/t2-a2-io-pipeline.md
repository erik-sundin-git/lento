# T2-A2: Decoding, Audio Output and the Real-Time Pipeline

The recommendations work in either C++ or Rust. Where the language changes the choice, both are given.

## 1. Decoding

| Option | Format coverage | Video containers | Seeking | Licence / deps | Notes |
|---|---|---|---|---|---|
| **FFmpeg (libavformat/libavcodec + libswresample)** | All: MP3, WAV, FLAC, Vorbis, Opus, AAC, ALAC, WMA, AIFF, APE… | mp4/m4a/mkv/webm/avi/mov, picks the best audio stream | Keyframe/packet-level. Sample-accurate needs decode-and-discard | LGPL/GPL, large shared libs, available on every distro | De facto standard. Handles encoder delay (`skip_samples`, MP4 edit lists, LAME/iTunSMPB gapless). Rust bindings via `ffmpeg-next`/`rsmpeg` |
| **Symphonia (Rust)** | MP3, WAV, FLAC, Vorbis, AAC-LC, ALAC, PCM. **No Opus**, no HE-AAC(v2) yet | MP4/M4A, MKV/WebM (audio only) | Good. Has coarse and accurate seek modes | MPL-2.0, pure Rust, no system deps | Nice for a static binary. Gaps in Opus and HE-AAC mean a fallback is still needed |
| **libsndfile + mpg123** | WAV/AIFF/FLAC/Ogg Vorbis/Opus/MP3 (libsndfile ≥1.1) | None | Good (sf_seek is sample-accurate for PCM/FLAC) | LGPL | No AAC/ALAC/M4A and no video, so ruled out as the main decoder |
| **miniaudio built-in (dr_wav/dr_flac/dr_mp3)** | WAV, FLAC, MP3 only (Vorbis via stb_vorbis) | None | Sample-accurate | Public domain, single header | Too narrow on its own. Fine as a zero-dep fallback for tests |

**Recommendation: FFmpeg as the single decoder backend**, behind a small `Decoder` interface (`open`, `info`, `read_frames(float*, n)`, `seek(frame)`). It is the only option that covers M4A/AAC (including HE-AAC), ALAC, Opus and audio from mp4/mkv in one dependency. GPL is acceptable, so licensing is not a problem. If the team picks Rust, keep Symphonia as an optional pure-Rust feature for builds without FFmpeg, falling back to FFmpeg for Opus and HE-AAC. Always resample to the device rate once, at load time, with libswresample or libsoxr at high quality. The stretcher then never has to resample on the fly.

**Sample-accurate seeking and gapless trimming.** Container seeks land on a packet or keyframe *before* the target. We then decode forward and discard frames up to the exact target frame. Encoder priming must be stripped at load time: MP3 (LAME/Xing header, about 1105 samples), AAC (about 2112 samples, `iTunSMPB` or the edit list) and Opus (`pre_skip`). If it is not stripped, loop points and the "time 0:00" position drift by 25–50 ms between formats. FFmpeg does this when `AV_CODEC_FLAG2_SKIP_MANUAL` is unset and edit lists are honoured. Write a regression test for each format: a click at a known sample must land at the same frame index.

### Decode the whole file to RAM vs. stream

Memory math for 32-bit float, interleaved stereo:

- 10 min @ 44.1 kHz: 600 s × 44 100 × 2 ch × 4 B = **211.7 MB**
- 10 min @ 48 kHz: **230.4 MB**. The same at int16 is 105.8 MB.
- 60 min @ 48 kHz float: **1.38 GB** (live recordings, audiobooks)

**Recommendation: decode fully to RAM as float32**, at the device sample rate. A practice tool seeks constantly: loop jumps, scrubbing, marker clicks and reverse-free random access. The waveform overview and the key/tempo analysis also need the whole signal. With a RAM buffer, seeking costs nothing and is exact. It also removes all I/O and decoder work from the real-time path.

Details:
- **Progressive load:** a background thread decodes into a pre-reserved buffer, sized from the container duration plus a margin. It publishes an atomic `frames_ready` counter, so playback can start in under 200 ms while the rest decodes. A seek past `frames_ready` waits briefly or is clamped. For large files, use chunked storage (for example 1-second blocks in a vector of pointers) so the buffer never has to be reallocated.
- **Peak overview:** compute min/max per 256 frames during decode for the GUI waveform.
- **Safety valve:** above a threshold (default 45 min, configurable), store as int16 (half the memory, converted to float during the callback's copy step). Alternatively, spill to an mmap'd temp file. Streaming is only needed as a last resort and is not in the MVP.

## 2. Audio output on Linux

Most current desktops (Fedora, Ubuntu ≥22.10, Debian 12+, Arch) run PipeWire. It accepts clients through its native API and through pipewire-pulse, pipewire-jack and pipewire-alsa. So nearly any backend works, and the question is which one to code against.

| Option | Linux backends | Latency control | Notes |
|---|---|---|---|
| Raw ALSA | ALSA (→ PipeWire via `pipewire-alsa` plugin) | Good | Low-level and fiddly (xruns, period config). Not portable |
| Native PipeWire | PipeWire | Excellent, plus graph routing | Linux only, and the API is still evolving |
| JACK | JACK / pipewire-jack | Excellent | Pro users like it, but it is the wrong default for a consumer practice app |
| **miniaudio** (C, single header) | PulseAudio, ALSA, JACK (PipeWire backend in recent versions) | Good, fixed-size callback option | Public domain. Also CoreAudio/WASAPI. Tiny |
| **cpal** (Rust) | ALSA, JACK (feature flag) | OK | Standard in Rust. Reaches PipeWire through pipewire-alsa. Device enumeration on ALSA is noisy |
| PortAudio | ALSA, JACK, OSS | OK | Mature but slow-moving. No PulseAudio/PipeWire host API in stable releases |
| RtAudio | ALSA, PulseAudio, JACK | OK | Small C++ library, MIT-like licence, decent |
| JUCE | ALSA, JACK | Good | Pulls in a whole framework (GPL/commercial). Only worth it if the GUI is also JUCE |

**Recommendation:** in C/C++, use **miniaudio**. In Rust, use **cpal** with the `jack` feature optional. Either way, the device layer sits behind a thin `AudioSink` trait so it can be swapped later, for example for a native PipeWire backend. Default to the shared/Pulse-compatible path with about 20 ms buffers (1024 frames @ 48 kHz). A practice tool does not need sub-5 ms latency, but it does need a responsive control feel: speed, pitch and loop changes should be audible within about 50 ms. Open the stream at the device's native rate and make that the rate everything is resampled to at load.

## 3. Real-time thread design

### Rules for the audio callback
No allocation, locks, syscalls, logging, file I/O or unbounded loops on the audio thread. All buffers (stretcher scratch, EQ state, crossfade buffer) are pre-allocated at `prepare(max_block, sample_rate)`. The decoded song buffer is shared read-only through a reference-counted handle. When a new file is loaded, the old buffer is *retired* to the UI thread through a "garbage" SPSC queue, so the audio thread never frees memory.

### Communication
- **UI → audio:** a lock-free SPSC queue of fixed-size `Command` structs: `SetSpeed`, `SetPitch(semitones, cents)`, `SetEq`, `SetLoop{a,b,enabled}`, `Seek(frame)`, `Play/Pause`, `SetKaraoke`, `SwapSource(handle)`. In Rust use `rtrb` or `ringbuf`; in C++ use a small SPSC ring or `readerwriterqueue`. The callback drains the queue at the start of each block. Continuous parameters (volume, EQ gains) are smoothed per block to avoid zipper noise.
- **Audio → UI:** a second SPSC queue for events (`LoopWrapped`, `EndOfTrack`, `Xrun`), plus a seqlock or atomic snapshot struct for position (see below).

### Where the stretcher sits
Pull model: the device asks for N output frames, and the engine pulls from the stretcher until it has N. The stretcher pulls source frames from a **SourceReader**. The reader owns the read cursor in the RAM buffer and handles loop wrap and crossfade. Speed and pitch go to the stretcher (Rubber Band R3 or Signalsmith Stretch, chosen by agent T2-A1) as `time_ratio` and `pitch_scale`. Stretchers want variable input per fixed output, so call `available()/process()` in a loop with pre-allocated scratch. EQ, karaoke (mid/side cancel) and gain are placed after the stretcher, at output rate. If CPU becomes a concern, the karaoke filter could move before the stretcher, which is cheaper at speeds below 1.0. Prefer post-stretcher for consistency with the export path.

```
 ┌──────── UI / CLI thread ────────┐        ┌──── Loader thread ────┐
 │ transport, sliders, loop A/B    │        │ FFmpeg demux+decode   │
 │ playhead render (60 Hz)         │        │ trim priming, resample│
 └──┬──────────────────────────▲───┘        │ peaks, frames_ready   │
    │ SPSC Command queue        │ pos snap   └──────────┬────────────┘
    ▼                           │ + events             │ float32 PCM (RAM, read-only)
 ┌──────────────────────── Audio callback (RT) ────────▼──────────────────────┐
 │ drain cmds → SourceReader ──► Time-stretch/Pitch ──► EQ ──► Karaoke ──►    │
 │              (cursor, A-B     (Rubber Band /           (biquads) (M/S)     │
 │               loop, xfade)     Signalsmith)                                │
 │   ──► Gain/limiter ──► [interleave] ──► device buffer                      │
 │   publish {src_frame_at_output, out_frame_count, ratio, latency}           │
 └────────────────────────────────────────────────────────────┬───────────────┘
                                                              ▼
                                  AudioSink: miniaudio / cpal → PipeWire / ALSA / JACK
 Offline: same Engine::process(block) driven by a for-loop → Encoder (WAV/FLAC/MP3)
```

### Seamless A-B looping
The SourceReader treats the loop as part of the *source*. When the cursor would pass B, it emits an equal-power crossfade of length X (default 10 ms, settable from 0 to 50 ms) between the tail `[B−X, B)` and the head `[A−X, A)`. It then continues from A. Taking the head from before A keeps A as the exact point where full-level audio resumes. Because the stretcher only sees a continuous, click-free signal, there is no stretcher reset or flush, no transient smear and no gap. It also behaves the same at any speed. Edge cases:
- If the loop is shorter than 2X, clamp X.
- If A < X, take the head from A forward.
- Loop edits arriving mid-play apply at the next wrap, unless the cursor is already outside the new range. In that case, seek.
- A user **seek** works differently. Crossfade 5 ms from the old to the new output: keep the old stretcher output fading out while `reset()` and a pre-roll prime the stretcher at the new position. This needs a second stretcher instance or a short fade-to-silence. A 5 ms fade-out, reset and fade-in is acceptable for an MVP.

Optional "count-in gap": a settable pause of 0–N seconds at each wrap, used for practice. It is implemented as silence frames from the SourceReader.

### Accurate playhead with stretcher latency
What the user hears now is source material that entered the stretcher `L` output frames ago, plus device latency `D`. Per block, the audio thread records the **source frame of the first output sample in the block**. To do this it keeps a small ring of (output_frame → source_frame) anchors, pushed whenever source frames are fed. It interpolates using the current ratio, and offsets by the stretcher's reported latency (`getLatency()`/`getStartDelay()` in Rubber Band, input+output latency in Signalsmith). The audio thread publishes `{source_frame, output_frame_total, ratio, host_time}` through a seqlock. Host time comes from the callback timestamp (miniaudio/cpal provide it) or `CLOCK_MONOTONIC`.

The UI then extrapolates: `pos = source_frame + (now − host_time − D) × sr × speed`. This gives a smooth 60 fps playhead that matches what is heard, including across loop wraps: wrap events carry their anchor, so the UI does not draw the head running past B. Device latency D comes from the backend (`ma_device` period × periods, or cpal `StreamInstant` deltas). If it is unknown, it can be overridden in settings.

## 4. Offline render / export (CLI and GUI "Save as")

`Engine` is a plain object with `prepare()` and `process(out, n)`. The real-time callback is just one driver of it. The offline driver:

1. Load the source exactly as above (same decoder, same trimming and resampling).
2. Configure the same parameter set. Rubber Band offers an **offline/studied mode** that gives slightly better quality when a two-pass run is possible. Use it for export, and keep it behind a flag so that, by default, export sounds identical to playback.
3. Loop `process()` in blocks of 4096 frames as fast as the CPU allows. Prime the stretcher by discarding `getStartDelay()` frames at the start and flushing at the end (final `process` with `final=true`), so the output is exactly `round(len / speed)` frames long with no offset. Expect 20–100× real time on a modern CPU. Show a progress bar or `--progress`. Export runs in a worker thread so the GUI keeps playing.
4. For an export range, use the A-B selection, optionally repeated N times with the same crossfaded wraps. This is useful for practice MP3s on a phone.
5. **Encoders:**
   - WAV via FFmpeg `pcm_s16le/s24le/f32le`, or write it directly (trivial).
   - FLAC via FFmpeg's native encoder or libFLAC.
   - MP3 via **libmp3lame**, through FFmpeg or directly (V2 VBR default, `--bitrate`).
   - Optional: Opus/AAC via FFmpeg.

   Apply TPDF dither when reducing to 16-bit. Copy basic tags (title/artist) and add "(slowed 75%, +2 st)" to the title.

CLI example: `asd render in.m4a -o out.mp3 --speed 0.75 --pitch -2 --loop 1:02.5-1:18 --repeat 4 --eq preset=bass-cut`.

**Testing hook:** the offline path makes the DSP deterministic and testable. Golden-file tests render known inputs and compare against references within a tolerance. They run in CI with no audio device.

## Summary of picks
- Decode: FFmpeg (optional Symphonia in Rust), full decode to RAM as float32, progressive load, priming trimmed, resampled once at load to the device rate.
- Output: miniaudio (C/C++) or cpal (Rust) behind an `AudioSink` trait, on PipeWire via its compatibility layers.
- RT: SPSC command, event and garbage queues, a seqlock position snapshot, zero allocation. The loop crossfade lives in the SourceReader *before* the stretcher.
- Export: the same `Engine` driven offline, encoded with FFmpeg and LAME.
