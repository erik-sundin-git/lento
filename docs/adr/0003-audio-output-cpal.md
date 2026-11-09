# ADR 0003: Audio output through cpal 0.18, native PipeWire host first

- Status: accepted (owner, 2026-11-09)
- Date: 2026-11-09

## Context
PLAN.md §2 says: "`cpal` (ALSA → PipeWire) behind our own `AudioOutput` trait. A native PipeWire backend can be added later. Buffers are 20–40 ms." M0 spike 3 checks four things: whether that path works, what latency cpal reports, how it behaves on hot-plug, and how it reports xruns.

Since the research was written, cpal 0.18 (2026-06, now 0.18.2) added **native PipeWire and PulseAudio hosts**. It also added unified `ErrorKind`s (`Xrun`, `DeviceChanged`, `DeviceNotAvailable`), `Stream::buffer_size()` and `Stream::now()`, and it no longer auto-starts streams. cpal is Apache-2.0, which is compatible with GPL-3.

Test machine: an i7-8650U laptop running NixOS. **It runs PulseAudio 17, not PipeWire.** The default sink is Bluetooth A2DP (AirPods), and a built-in analog sink is also present. To get PipeWire numbers, the spike starts a **private, hardware-free PipeWire 1.6.11 daemon** (`spikes/cpal-pipewire/pw-private.conf`). It has two null sinks, runs at a 48 kHz graph, has no session manager, and uses a short-lived socket directory. All runs played silence for at most 2 s. The probe and scripts are in `spikes/cpal-pipewire/`.

## Decision
1. **Use cpal 0.18 behind our own `AudioOutput` trait** (draft in `spikes/cpal-pipewire/src/lib.rs`). This confirms PLAN.md §2.
2. **Change the host order on Linux:** cpal's native **PipeWire host** comes first (Cargo feature `pipewire`, on by default on Linux). The **ALSA host** is the fallback when no PipeWire daemon runs, which covers PulseAudio-only and bare-ALSA systems. The PulseAudio and JACK hosts stay optional features and are off by default. The "native PipeWire backend later" item in PLAN.md is now provided by cpal itself, so we don't write one with `pipewire-rs`.
3. **Always request a fixed buffer:** `BufferSize::Fixed(1024)` at the device's rate, which is 21.3 ms at 48 kHz and inside the plan's 20–40 ms. Never use `BufferSize::Default`: on cpal's PulseAudio host it gave a 2 s buffer. Treat the size we get as a hint, never a guarantee: the render path must accept any callback length.
4. **Get latency from the timestamps, on every callback:** `latency = timestamp().playback − timestamp().callback`. The playhead estimator compares these instants with `Stream::now()`, never with `Instant::now()`. The audio thread publishes `{frames_before, callback_ns, playback_ns}` for the estimator (CLAUDE.md rule 3: atomics or a seqlock only).
5. **Detect xruns twice:** from cpal's `ErrorKind::Xrun`, and from our own frame-clock check (frames consumed against stream time). Some hosts never report xruns (see Evidence).
6. **Device policy:** open the *default* device and let the sound server route it. Treat `DeviceChanged` as "re-read latency". Treat `DeviceNotAvailable` and `StreamInvalidated` as "rebuild on default, pause, notify". Also count a stream that stops calling back for more than 500 ms while playing as lost. The error callback can run on the audio thread, so it may only push to a lock-free queue.
7. Tests use the `NullOutput` backend, a thread driven by an injectable `Clock`. Its `ManualClock` makes tests deterministic.

**Owner amendment (2026-11-09):** the Linux host order is **PipeWire → PulseAudio → ALSA**. The PulseAudio host always runs with a fixed buffer, never the default. Reason: the development machine runs PulseAudio 17, where ALSA through the pulse plugin gives about 90 ms of latency in bursts.

## Consequences
- The `pipewire` feature links `libpipewire-0.3` through bindgen. The flake already provides `pipewire` and `libclang`, so `flake.nix` needs no change. Flatpak gets the PipeWire socket by default.
- Without a running PipeWire daemon, `PipeWire` is missing from `cpal::available_hosts()` and opening it returns `HostUnavailable`, so falling back is a simple check.
- On PulseAudio-only systems (like this machine) we go through ALSA and the pulse plugin. It works, but callbacks come in bursts, the buffer size isn't honoured, xruns can trigger floods of `BackendError`, and reported latency is about 90 ms. That's acceptable for a practice tool. The error queue must rate-limit and coalesce.
- The playhead estimator must low-pass `playback` (the ALSA-on-pulse path jitters by ±7 ms) and must not assume a constant callback period.
- Some things are still unverified on a real PipeWire desktop with WirePlumber: Bluetooth latency reporting, whether the default stream follows a removed device, and `node.latency` negotiation when other clients ask for smaller quanta. Add these to the nightly loopback check from `t4-a3` §5.6.
- New dependency: `cpal` 0.18 (Apache-2.0), plus `pipewire` 0.10 (MIT) through the feature. This needs the human's approval (CLAUDE.md rule 5).

## Evidence
All numbers come from `spikes/cpal-pipewire` (`cargo run --release -- <host> <mode>`, `run-private-pipewire.sh`). Latency means `playback − callback` from `OutputCallbackInfo`, as p50 (p99) in the steady state.

**Hosts that build:** ALSA (default), plus `pulseaudio`, `pipewire` and `jack` all compile with the existing flake (44 s clean release build with all four). At runtime, JACK has no server here (`default_output_device() = None`). PipeWire is `HostUnavailable` on the system daemon, but works against the private daemon.

**Supported configs:**
- ALSA `default` (via pulse): 2 ch, 1–768000 Hz, F32/I16/…, buffer 16–174763 frames. Default config: 48 kHz F32.
- PulseAudio host: 1–768000 Hz, I16/F32, buffer 1–524288. Default config: the **sink's** rate (44.1 kHz on Bluetooth, 48 kHz on analog) as I16.
- PipeWire host: exactly the graph rate (48000), F32, buffer 32–2048, which is the graph's min and max quantum. Devices are `pipewire:output_default`, `pipewire:sink_default` and one per node.
- Direct `hw:` devices are busy under a sound server (expected), and `plughw` accepts anything.

**Buffer size: request against delivered frames per callback (latency):**

| Path | Default | Fixed(256) | Fixed(512) | Fixed(1024) | Honoured? |
|---|---|---|---|---|---|
| PipeWire host (private daemon, null sink) | 1024 (21.33 ms) | 256 (5.33) | 512 (10.67) | 1024 (21.33) | **Exactly.** Period jitter by stream clock is 0. Wall-clock p99 is +2.5 ms |
| ALSA host → pipewire-alsa → private daemon | 512 (21.2) | 256 (10.6) | 512 (21.2) | 1024 (42.6) | Exactly. Latency is 2 periods |
| ALSA host → pulse plugin → BT sink | 512 (89.8) | **170** (89.7) | **341** (89.9) | **682** (89.1) | No: 2/3 of the request, in bursts (p50 interval 0.04 ms, then a 14.6 ms gap) |
| PulseAudio host → BT sink (44.1 kHz) | **88200, 2 s** (2025) | 512 (50.9) | 640/1024 (62.5) | 1280/2048 (71.3) | No: `buffer_size()` says N, callbacks get up to 2N |
| PulseAudio host → analog sink | n/a | 256–512 (6.75) | 512–1024 (12.9) | 1024–2048 (23.6) | Roughly |

**Timestamps:**
- `callback` is the callback instant on the stream clock. `Stream::now()` advanced 1500.06 ms in 1500.08 ms of wall time on every host.
- `playback` is the predicted DAC instant, and `playback − callback` is a usable output-latency estimate. It changed live when a stream moved from a null sink to Bluetooth: 23 → 71 ms on the pulse host, 30 → 85 ms on ALSA.
- On the PipeWire host the steps are exact: `playback[n+1] − playback[n]` equals the buffer duration to within 0.00 ms.
- On ALSA via pulse the latency jitters 82–97 ms within a run.
- One anomaly: the pulse host with Fixed(256) on Bluetooth consumed only **35.3 k frames/s against 44.1 k nominal** and reported no error. That is a silent underrun.

**Device change and disappearance:**
- *PulseAudio (this machine).* Two private null sinks were loaded with `pactl load-module module-null-sink`. Only our own stream was moved (`pactl move-sink-input`), the sink it sat on was then unloaded, and the user's default sink was never changed. On both the pulse and ALSA hosts the server moved the stream to the fallback sink, the stream kept running, and **cpal reported no event at all**. Only the latency in the timestamps changed. A stream pinned to a pulse device that was then unloaded also kept running (the server rescued it), with no event.
- *PipeWire (private daemon).* Changing `default.audio.sink` in the metadata produced **`ErrorKind::DeviceChanged`** about 1.15 s into the run. When the sink the stream was linked to was destroyed, the stream **stopped calling back, with no error**. There is no session manager to relink it, and WirePlumber would normally do that. This is why decision 6 includes the 500 ms "no callbacks" watchdog.

**Xruns under a simulated heavy callback** (busy-wait for X % of the period, plus a 150 % spike every 50th callback; 512 frames, 2 s):

| Path | 30 % | 50 % | 90 % | 120 % |
|---|---|---|---|---|
| ALSA → pulse → BT | 0 xruns | 0 (1 at startup in one run of 3) | 1 xrun, 3 `BackendError` | **51 `Xrun` + 282 `BackendError`** (`snd_pcm_avail_delay` EIO); 38.4 k of 48 k frames/s |
| ALSA → pipewire-alsa | – | – | – | **20 `Xrun`**, nothing else; 37.4 k frames/s |
| PulseAudio host → BT | 0 | 0 | 0 | **0 reported**, though only 35.3 k of 44.1 k frames/s were consumed |
| PulseAudio host → analog | 0 (47.3 k/s) | 0 (47.1 k/s) | 0 (40.0 k/s) | 0 (32.1 k/s) |
| PipeWire host (null sink) | – | – | 0, 48.0 k/s (no loss) | **0 reported**, 39.8 k frames/s |

So the ALSA host reports xruns. The pulse and PipeWire hosts did not, at least against a null-sink driver; a real ALSA driver node may differ. Hence decision 5.

**Null backend:** `NullOutput` + `ManualClock`. Three tests pass (`cargo test` in the spike). They check callback count, frame counter, timestamps and latency over 1 s of fake time, that a paused stream doesn't render, and xrun injection. The loop that renders preallocates its buffer and doesn't allocate.
