<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Architecture

Lento is practice software for musicians: time-stretch and pitch shift, A-B loops, markers, speed trainer, EQ, stems and export. A GUI (`lento-gui`) and a CLI (`lento`) share one engine. Rust workspace, Linux first.

## 1. Crates and dependency rules

| Crate / app | Owns |
|---|---|
| `types` | Plain shared values and parsers (`Speed`, `Pitch`, `Time`, loops, markers). No I/O. |
| `decode` | File to gapless f32 `Pcm` (Symphonia), background decode. |
| `dsp` | `Stretcher` trait, Rubber Band adapter, `Chain`, `LoopReader`, `StemMix`, EQ, limiter. No I/O, no threads. |
| `audio-out` | `AudioOutput` trait: cpal and null backends. |
| `analysis` | Waveform peaks and the lock-free peak pyramid. |
| `stems` | Stem separator trait, jobs, FLAC cache, model download, ONNX and external backends. |
| `session` | Per-song JSON session store and song identity. |
| `config` | Layered settings and `config.toml` writer. |
| `engine` | The player: commands in, events out, control, DSP and audio threads. |
| `control` | Toolkit-free actions and view logic shared by GUI and terminal player. |
| `render` | Offline export through the same `dsp::Chain`. |
| `platform` | Placeholder: `lib.rs` is only a doc comment ("OS integration: MPRIS, MIDI, hotkeys, portals"); no code, no dependents. |
| `testkit` | Dev-only signals, measurements, alloc checks. |
| `apps/cli`, `apps/gui` | Frontends (`lento`, `lento-gui`). |
| `xtask` | Repo tooling (`check`, `golden-update`, ...). |

Dependency graph (from `cargo metadata --no-deps`, normal deps only):

```mermaid
graph TD
  config --> types
  dsp --> types
  session --> types
  engine --> analysis
  engine --> audio-out
  engine --> decode
  engine --> dsp
  engine --> types
  render --> decode
  render --> dsp
  render --> types
  stems --> decode
  stems --> dsp
  control --> engine
  control --> session
  control --> stems
  control --> types
  cli --> config
  cli --> control
  cli --> engine
  cli --> render
  cli --> session
  cli --> types
  gui --> config
  gui --> control
  gui --> engine
  gui --> render
  gui --> session
  gui --> types
  xtask --> testkit
```

Rules: frontends use only engine, render, session, config, control (plus types); `dsp` has no I/O and no threads; `control` is toolkit-free; `types`, `dsp`, `session`, `engine` stay free of desktop-only assumptions; export runs the same `dsp::Chain` as playback.

## 2. Threads and real-time rules

Threads in a running player (names are the `thread::Builder` names in the source):

| Thread | Started by | Job |
|---|---|---|
| UI / terminal loop | frontend | Reads `engine.snapshot()`, sends `Command`s, draws. Never blocks on the engine. |
| `engine-control` | `Engine` (`crates/engine/src/lib.rs`) | State machine: owns commands, events, loads, loops, trainer. The `Playback` seam is called only here. |
| `engine-dsp` | `crates/engine/src/audio/mod.rs` | Runs `Dsp::step` (source reader, stem mix, stretcher, `dsp::Chain`) and writes samples plus position marks into an `rtrb` ring (~50 ms) that the output callback reads; commands arrive on a `ToDsp` `rtrb` queue, parameters as atomics. See the diagram at the top of `crates/engine/src/audio/rt.rs`. |
| `engine-audio-worker` | `crates/engine/src/audio/worker.rs` | Builds and warms up stretchers and chains off the real-time threads (R3 allocates in its first `process()` calls) and drops what the real-time threads hand back on the `Trash` queue. |
| audio callback | cpal (via `AudioOutput`) | Copies finished frames to the device. `RenderFn` is `rt-critical`. |
| `decode` | `lento-decode` | Background decode; publishes progress and peaks as it goes. |
| `wave-fill` | `lento-control` | One per song: fills waveform columns from the pyramid or raw PCM. |
| `export` | `render::background` | Offline export for the GUI. |
| `lento-model-dl`, stem job | `lento-stems` | Model download and separation jobs. |

How they talk:

- Frontend to engine: `engine.send(Command)` (never blocks). Engine to frontend: `Event`s on a crossbeam `Receiver`.
- Engine to UI, polled: `PlayerSnapshot`, published lock-free before each event is sent.
- Control thread to DSP and audio threads: lock-free queues (the engine depends on `rtrb`, single producer, single consumer) and atomics.
- Audio thread to playhead estimator: `{frames_before, callback_ns, playback_ns}` through atomics or a seqlock (ADR 0003). The estimator compares these with the stream clock, never with `Instant::now()`.
- Decoder to waveform: the peak pyramid packs `(min, max)` i16 pairs into `AtomicU32` and publishes progress with one `valid_frames` atomic (ADR 0004).
- The audio error callback may run on the audio thread, so it only pushes to a lock-free queue.

Real-time rules (CLAUDE.md rule 3). Inside the audio callback and the DSP render thread:

- no allocation, no locks, no syscalls, no logging, no panics;
- talk to the rest of the program only through lock-free queues (`rtrb`), atomics and seqlocks (the playback `Stamp`, the effect cells); replaced objects go back on a queue to be dropped elsewhere;
- mark such functions `rt-critical` (doc comment) and keep them that way when you edit them;
- tests wrap the callback in `assert_no_alloc` (see `crates/dsp/tests/dsp/chain.rs`, `eq.rs`, and `crates/audio-out/src/monitor.rs`).

Rubber Band R3 allocates heavily during its first `process()` calls, and `reset()` allocates (so does R2's `set_time_ratio`). So `RubberBand::new`, `warm_up`, `configure`, `reset` and `Chain::new` run off the real-time threads; the warmed instance is swapped in with `swap_stretcher` and the old one is collected with `take_retired`. `set_speed` and `set_pitch_cents` are real-time safe only when `live_changes_rt_safe()` is true; otherwise the engine builds, warms and swaps a spare. A loop wrap never resets the stretcher (section 3).

Other threading rules: `dsp` starts no threads; `session::Store::save`, `config::write_edits` and `control::session::open_song` do blocking file I/O, so call them off the UI thread.

## 3. Signal path

```
file -> decode -> source reader (loops) -> [stem mixer] -> channel matrix
     -> Stretcher -> EQ -> gap / count-in -> volume -> limiter -> audio-out
```

1. **Decode** (`lento-decode`, Symphonia; FFmpeg is an optional cargo feature, ADR 0002). Output is gapless f32 `Pcm`: each format's encoder delay at the start is removed while decoding. Opus uses `symphonia-adapter-libopus`.
2. **Source reader** (`dsp::LoopReader<R: SeekSource>`). A-B loop wraps are crossfaded here, before the stretcher. The stretcher is never reset on a wrap, so there is no click and no latency hiccup.
3. **Stem mixer** (`dsp::StemMix`, a `SeekSource`). With stems loaded, the N stems are summed with per-stem gain, mute and solo (20 ms glides) before the one stretcher. There is still exactly one stretcher and one chain. The source is then `LoopReader<StemMix>`.
4. **Stretcher** (`dsp::Stretcher` trait). Rubber Band v3 through our own bindgen wrapper (ADR 0001): R3 finer by default, R3 short-window (`OptionWindowShort`) while dragging a slider and in low-CPU mode. Signalsmith Stretch is the second engine and the one a mobile build would use. `stretch::build_live` builds THE live and export stretcher. At neutral settings (100 %, 0 cents) or bypass a dry lane plays, because R3 is not transparent at 100 %.
5. **`dsp::Chain`** order: source, channel matrix (channel modes, balance), stretcher, EQ, gap and count-in, volume, limiter. A wrapper `Source` must forward `take_seam`, or gaps and count-ins are lost.
6. **Audio out** (`audio-out`, ADR 0003). cpal 0.18 behind `AudioOutput`: PipeWire host first, ALSA fallback, fixed 1024-frame buffer requested but treated as a hint (the render function must accept any length). The device rate wins; resampling is the caller's job. Streams start paused.

Export (`lento-render`) runs the same `Chain` over a decoded `Pcm`, faster than real time, with `build_live` as the stretcher so the file matches what you heard (`offline_stretch: true` is opt-in and differs in phase). Stem mixes are exported with `render::mix_stems`, which uses the same `dsp::StemMix`. Encoders: WAV, FLAC, Ogg Vorbis, Opus, and MP3 behind the `mp3` feature (ADR 0007).

Times are always seconds of the original song, never of the stretched output. Speed is a ratio (0.2 to 2.0), pitch is in cents (plus or minus 1250). Real-time stretchers emit extra frames after the end, so a render cuts its output to `round(len / speed)` frames.

## 4. Stems

`lento-stems` splits a song into any number of stems (never assume four).

- `StemSeparator` (object safe, `Send`): `separate(&Pcm, progress, cancel) -> Stems`. The input must be fully decoded. `Stems::new` checks that all stems share rate, channels and length.
- Backends: `OnnxSeparator` (cargo feature `onnx`, default on; HTDemucs graphs through `ort` on the system onnxruntime 1.24 or later, ADR 0008), `ExternalSeparator` (desktop only; runs the user's `demucs` or `audio-separator` CLI as a subprocess) and `FakeSeparator` for tests. A backend that cannot run returns `StemError::Unavailable`; the rest of the app works.
- `SeparationJob::spawn` runs a separator on its own thread with progress, cancel and `join`. Cancel leaves no cache files.
- **Cache:** `<root>/<fast_id>/<model>/<stem>.flac`. A model directory counts as complete only with its `.complete` marker. A re-split of one stem is `<root>/<fast_id>/<model>/<parent stem>/<model2>/`. The key is the song's `fast_id` string (the stems crate does not depend on `session`).
- **Models:** `$XDG_DATA_HOME/lento/models/<id>.onnx` (else `~/.local/share/lento/models`). `ModelStore` holds a manifest (`MODELS`, default `htdemucs`) with a SHA-256 per file and checks it after download. Models are never bundled and never downloaded automatically: the user starts the download (`ModelDownload::start`; dropping it cancels). Licence notes: `docs/legal/MODELS.md`.
- **Frontends** reach stems only through `lento_control::stems` (`open`, `Split`, `stem_tracks`) and `control::mixer`. The engine plays stems via `Command::LoadStems(StemTracks)`; levels live in `Session::stems`.
- Stems are held as shared 16-bit buffers (`StemPcm`, one `Arc<[i16]>` per stem), so live playback and export share one copy.

## 5. Sessions and config

**Sessions** (`lento-session`, SPEC-SESS, ADR 0005):

- One JSON file per song in `$LENTO_SESSION_DIR`, else `$XDG_DATA_HOME/lento/sessions`, else `~/.local/share/lento/sessions`. `index.json` (path to song) and `recent.json` are last-writer-wins.
- The key is the song's `fast_id`: BLAKE3 over the first MiB, last MiB and size (a file of 2 MiB or less is hashed whole). A moved file is found again by relink.
- Format version `CURRENT_VERSION = 1` (`crates/session/src/lib.rs`). Older files go through the crate-private `migrate` (`migrate.rs`; v1 is current, so it does nothing today). A newer `version` opens read-only (`Status::ReadOnly`; `save` returns `SessionError::ReadOnly`). A file that does not parse is renamed `.corrupt-<time>` and `Status::Recovered` is returned.
- Writes are atomic (temp file and rename). Every struct has a flattened `extra`, so unknown fields round-trip.
- New fields are added additively without a version bump (stems, gap unit, loop packs).
- **v1 freeze (M6-08, for 1.0):** `crates/session/tests/v1_freeze/mod.rs` loads `fixtures/session-v1-full.json`, which sets every field. `apps/cli/tests/cli/freeze.rs` pins every subcommand, flag, alias and positional of the clap tree to `snapshots/cli-flags-v1.txt`. Removing or renaming something fails these tests. Changing the format after 1.0 needs a version bump and a migration.

**Config** (`lento-config`, SPEC-CLI-030, ADR 0006):

- File: `$XDG_CONFIG_HOME/lento/config.toml` (override: `--config` or `LENTO_CONFIG`; a missing default file is fine, a missing named one is an error).
- Precedence: flag, then env, then session, then file, then built-in default. Each `Setting<T>` records its `Source`.
- Env keys read: `LENTO_DEVICE`, `LENTO_SESSION_DIR`, `LENTO_LOG`, `LENTO_CONFIG`.
- Bad or unknown keys become `Warning`s, never load failures. `write_edits` (toml_edit) changes the file in place and keeps comments and unknown keys.

## 6. Testing

- **Layout:** one integration-test binary per crate: `crates/<crate>/tests/<crate>/main.rs` with modules (`decode`, `dsp`, `engine`, `config`, `control`, `render`, `stems`, `types`; apps use `apps/cli/tests/cli/main.rs` and `apps/gui/tests/gui/main.rs`). New tests go into a module, never a new `tests/*.rs` file. Some crates still have older single-file tests (for example `crates/render/tests/golden.rs`, `crates/session/tests/store.rs`, `crates/analysis/tests/pyramid.rs`).
- **Headless:** tests use the null audio backend (`NullOutput` with `ManualClock`, or `Engine::new` with no sound). Never rely on a real sound card.
- **Signals:** `lento-testkit` makes test signals in code and measures them; prefer it to committed audio. Committed audio must be CC0, public domain, CC-BY or CC-BY-SA and listed in the fixtures manifest.
- **Real-time:** wrap `rt-critical` code in `assert_no_alloc`.
- **Golden renders:** compared within tolerances, never bit for bit. References are in `crates/render/tests/golden/`; regenerate with `cargo xtask golden-update` (the PR needs the `golden-update` label).
- **GUI tests:** the Qt GUI (`apps/gui`, not in `default-members`) is checked with `cargo xtask check --part qt` (clippy, `qmllint`, tests on Qt's `offscreen` platform; goldens under Xvfb with lavapipe). Goldens are re-recorded once per merged batch, not per branch.
- **Flaky tests:** a short owner-approved list in `.config/nextest.toml` gets one retry (a pass on retry shows as FLAKY). Add to it only with the owner's OK.
- **Commands:** `cargo xtask check` runs fmt, clippy, nextest plus doctests, `cargo deny` and the vendor-name grep, as CI does. `cargo xtask check --changed` runs only changed crates and their dependents. Build plus tests should stay at about 10 to 15 minutes. Use `nix develop -c <cmd>` outside direnv. Keep output small (`-q`, `| tail`).

## 7. Index

Architecture decision records (`docs/adr/`):

| ADR | Decision |
|---|---|
| 0001 time-stretch | Rubber Band through our own C-API bindings; R3 default, R3 short-window for drags and low CPU; pitch held within 0.05 cents. |
| 0002 decoder | Symphonia by default, FFmpeg optional; Opus via `symphonia-adapter-libopus`. |
| 0003 audio output | cpal 0.18 behind `AudioOutput`; PipeWire host first, ALSA fallback; fixed 1024-frame buffer; latency from timestamps; two xrun detectors. |
| 0004 GUI | egui/eframe on wgpu (superseded by Qt 6 / QML, ADR 0012). |
| 0005 sessions and terminal UI | BLAKE3 `fast_id` session key; JSON store; ratatui and crossterm terminal player. |
| 0006 GUI, control, packaging | `apps/gui` crates, the shared `control` crate, `toml_edit` config writer, Rust 1.95 minimum. |
| 0007 export encoders | Ogg Vorbis, Opus (shared libopus) and optional LGPL MP3 (`mp3` feature); no FFmpeg for video. |
| 0008 stems | HTDemucs ONNX graphs through `ort` on a system onnxruntime; models downloaded on demand, checked by SHA-256, never bundled. |

Other places:

- `docs/api/<crate>.md`: one-page context pack per crate (public API, invariants, gotchas); read its `## Summary` for crates you use, and update it in the same PR when a public API changes. Packs exist for analysis, audio-out, cli, config, control, decode, dsp, engine, render, session, stems, testkit, types.
- `docs/spec/`: the clean-room functional specification (`SPEC-PLAY`, `SPEC-LOOP`/`MARK`/`TRAIN`, `SPEC-DSP`, `SPEC-SESS`, `SPEC-EXP`, `SPEC-CLI`, `SPEC-GUI`, `SPEC-INPUT`). The spec is the contract.
- `PLAN.md` (roadmap, section 4 is the layout), `docs/milestones/STATE.md` (current state), `docs/legal/` (licences, models), `docs/research/` (background, read only when an issue points to it).
