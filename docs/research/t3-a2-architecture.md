# T3-A2: Software Architecture & Repo Layout

Assumes Rust (Cargo workspace). The design is language-agnostic. C++ differences are noted in brackets.

## 1. Module breakdown

Each module is one crate [C++: one CMake library target]. Frontends never touch DSP or audio devices directly. They talk only to `engine` (live playback) and `render` (offline jobs).

| Crate | Responsibility | Key deps |
|---|---|---|
| `asd-types` | Shared plain data: `Speed`, `Semitones`, `Cents`, `SamplePos`, `LoopRegion`, `Marker`, `EqBand`, error enums. No I/O. | serde |
| `asd-decode` | File to interleaved f32 PCM. Probe, seek, metadata, content hash. | symphonia (pure Rust) or ffmpeg feature |
| `asd-dsp` | Real-time processing chain: time-stretch/pitch (Rubber Band behind a `Stretcher` trait), EQ biquads, karaoke (center-cancel, mid/side), fine tune, gain/limiter. Allocation-free `process()`. | rubberband FFI, optional signalsmith-stretch |
| `asd-audio-out` | Device enumeration, output stream, callback adapter, ring buffer. | cpal (ALSA/PipeWire/JACK/CoreAudio/WASAPI) [C++: miniaudio/RtAudio] |
| `asd-analysis` | Offline: waveform peak pyramid, BPM/beat estimate, key detection (later). Runs on worker threads. | rustfft |
| `asd-session` | Per-song settings model, file format, load/save, migrations, store lookup by hash. | serde_json, blake3 |
| `asd-engine` | Player state machine, command/event bus, owns decoder thread, DSP graph and output stream. Applies session state. | decode, dsp, audio-out, analysis, session |
| `asd-render` | Offline export: decode, DSP chain (same code as live), encode to WAV/FLAC/MP3/Ogg. Range/loop export, batch. | decode, dsp, session, hound/flac/lame |
| `asd-config` | App prefs (device, buffer size, default stretch quality, recent files, keybinds), XDG paths. | directories, toml |
| `asd-cli` | `asd` binary: `play`, `render`, `info`, `analyze`, `session get/set`. | engine, render, session, config, clap |
| `asd-gui` | Desktop app: waveform, transport, sliders, loop list, markers, EQ. | engine, render, session, config, GUI toolkit (egui/iced/Slint) [C++: Qt] |

### Dependency diagram

```
              asd-cli          asd-gui           (thin frontends)
                 \  \          /  /
                  \  +--------+--+--------+
                   \          |           |
                    v         v           v
                 asd-render  asd-engine  asd-config
                   |  \     /  |  |  \
                   |   \   /   |  |   +--------> asd-audio-out
                   |    v v    |  v
                   |  asd-dsp  | asd-analysis
                   |     |     |     |
                   v     |     v     |
                 asd-decode  asd-session
                     \       |       /
                      v      v      v
                        asd-types
```

Rules: no cycles. `dsp` has no I/O and no threads, so it can be unit-tested with synthetic buffers. `engine` is the only crate that spawns the RT stream. `render` reuses `dsp::Chain` so exported audio matches what you hear, bit for bit with the same parameters.

## 2. Public engine API (sketch)

The API is command-in, event-out over channels, so a GUI event loop, a CLI REPL, or a future IPC/D-Bus layer can drive it the same way. Calls never block on audio.

```rust
pub struct Engine { /* handle; Clone + Send */ }

impl Engine {
    pub fn new(cfg: EngineConfig) -> Result<(Engine, Receiver<Event>), EngineError>;
    pub fn send(&self, cmd: Command);              // fire-and-forget, non-blocking
    pub fn snapshot(&self) -> PlayerSnapshot;       // lock-free read of latest state
    pub fn waveform(&self) -> Option<Arc<PeakPyramid>>;
}

pub enum Command {
    Load { path: PathBuf, apply_session: bool },
    Unload,
    Play, Pause, Stop, TogglePlay,
    Seek { pos: Time },                       // Time = seconds f64 in source timeline
    Nudge { delta: Time },
    SetSpeed(f32),                            // 0.25..=2.0 (ratio, 1.0 = original)
    SetPitch { semitones: f32, cents: f32 },  // -12..+12 st, +-50 cents fine tune
    SetLoop(Option<LoopRegion>),              // A-B; LoopRegion{a,b,count:Option<u32>,pre_roll}
    SelectLoop(LoopId), SaveLoop{name: String},
    AddMarker { at: Time, label: String }, RemoveMarker(MarkerId), JumpToMarker(MarkerId),
    SetEq(EqSettings),                        // N parametric bands + bypass
    SetKaraoke(KaraokeMode),                  // Off | CenterCancel{strength} | LeftOnly | RightOnly | Mono
    SetVolume(f32), SetBalance(f32),
    SetStretchQuality(Quality),               // Fast | Standard | Finer (Rubber Band R2/R3)
    SpeedTrainer(Option<TrainerPlan>),        // auto-increase speed each loop pass
    SetOutputDevice(Option<DeviceId>),
    SaveSession, RevertSession,
    Shutdown,
}

pub enum Event {
    StateChanged(PlayState),                  // Empty | Loading | Ready | Playing | Paused | Error
    Loaded { info: MediaInfo, session: Session },
    LoadProgress { fraction: f32 },           // decode/analysis
    WaveformReady,
    Position { pos: Time, wall: Instant },    // throttled ~30 Hz
    LoopWrapped { pass: u32 },
    ParamsChanged(Params),                    // echo after applying (clamped values)
    SessionDirty(bool), SessionSaved,
    DeviceChanged(DeviceInfo), Xrun { count: u32 },
    Warning(EngineWarning),
    Error(EngineError),
}
```

State machine: `Empty -> Loading -> Ready <-> Playing <-> Paused`. Any state can go `-> Error`, and `Load` is accepted from any state (it cancels an in-flight load). Seek works in Ready, Paused and Playing. Parameter commands are accepted in every state and stored, so a frontend can set speed before it loads a file.

[C++: the same pattern as `std::variant<...>` commands, an SPSC queue, and a listener interface or Qt signals adapter. Keep the Qt types out of the engine library.]

## 3. Session / per-song file format

ASD remembers each song's settings automatically and restores them when the song is reopened. We do the same, keyed by content, so a file can be renamed or moved without losing its settings.

- **Format:** JSON (serde_json, human-diffable, easy for third-party tools). Config uses TOML, which is better for hand-edited prefs.
- **Location:** `$XDG_DATA_HOME/asd/sessions/<hh>/<hash>.json`, sharded by the first two hex chars. An optional "sidecar mode" writes `song.mp3.asd.json` next to the file, for portable libraries and sharing with a teacher.
- **Key:** BLAKE3 over the *decoded-independent* raw bytes. For large files, hash the first 1 MiB, the last 1 MiB, and the file size (`fast_id`) to avoid reading 100 MB on open. A full hash is computed in the background and stored as `content_hash`. Lookup order: sidecar, then `fast_id`, then a path index (`index.json` mapping path to hash, as a fallback for edited/retagged files, with a "relink?" prompt).
- **Versioning:** a top-level integer `version`. Migrations live in `asd-session/src/migrate/vN_to_vN1.rs`. Unknown fields are preserved (`#[serde(flatten)] extra`) so older builds don't destroy newer data. Writes are atomic: write to a temp file, fsync, then rename.

```json
{
  "format": "asd-session",
  "version": 1,
  "id": { "fast_id": "b3f:9a1c...", "content_hash": "blake3:77de...", "size": 8423112 },
  "media": { "last_path": "/home/u/music/solo.flac", "title": "Solo", "duration_s": 241.37, "sample_rate": 44100 },
  "playback": { "speed": 0.75, "pitch_semitones": 0, "cents": -12, "volume": 0.9,
                "stretch_quality": "finer", "karaoke": { "mode": "off" } },
  "eq": { "bypass": false, "bands": [ { "type": "peak", "freq": 120, "gain_db": -6, "q": 1.0 } ] },
  "loops": [ { "id": "l1", "name": "Bridge", "a": 62.10, "b": 70.85, "pre_roll_s": 1.0,
               "speed_override": 0.6 } ],
  "active_loop": "l1",
  "markers": [ { "id": "m1", "t": 12.0, "label": "Verse 1", "color": "#e0a030" } ],
  "position_s": 61.5,
  "updated": "2026-11-09T10:00:00Z"
}
```

Times are stored in seconds of the source timeline, independent of speed and sample rate. A "project" for multi-song setlists (later) is just a list of session ids plus order.

## 4. Config, logging, errors, threading

**Config:** `$XDG_CONFIG_HOME/asd/config.toml` (Windows `%APPDATA%`, macOS `~/Library/Application Support`, both via the `directories` crate). It is layered: built-in defaults, then the file, then env (`ASD_*`), then CLI flags. Example keys: `audio.device`, `audio.buffer_frames`, `dsp.default_quality`, `session.storage = "central"|"sidecar"`, `ui.theme`. There is a schema version and unknown-key warnings.

**Logging:** `tracing` with `tracing-subscriber`. The CLI logs to stderr with `-v/-vv` and `RUST_LOG`. The GUI logs to a rolling file in `$XDG_STATE_HOME/asd/logs/`. The RT thread **never** logs directly. It pushes fixed-size diagnostic records (xruns, clipping) into a lock-free queue that the control thread drains. [C++: spdlog.]

**Errors:** each library crate has a `thiserror` enum (`DecodeError`, `DeviceError`, `SessionError`...), and `EngineError` wraps them with context. Binaries use `anyhow` at the top level. Errors from engine threads become `Event::Error` and are never panics. Session-load failures degrade to defaults, with a warning, and back up the corrupt file. CLI exit codes: 0 ok, 1 usage, 2 I/O/decode, 3 device. [C++: `std::expected`/`tl::expected` and no exceptions across the RT boundary.]

**Threading model:**

```
 GUI/CLI thread ──Command (crossbeam chan)──> Control thread (engine actor)
       ^                                         |  owns state machine, session, params
       └──────────── Event chan ─────────────────┤
                                                 ├─> Decoder thread: file -> PCM, fills
                                                 │   source ring (or full in-RAM buffer)
                                                 ├─> Analysis pool (rayon): peaks, BPM
                                                 └─> param updates via triple-buffer /
                                                     atomics ──> RT audio callback
 RT audio callback (cpal): read source buffer at playhead -> dsp::Chain (stretch, EQ,
   karaoke, gain) -> device. No alloc, no locks, no syscalls, no logging.
```

- **Source buffering:** decode the whole song to RAM as f32. A 5-minute stereo song is about 100 MB, which is acceptable and makes seeking, looping and waveform instant, just as ASD does. Very long files fall back to a streaming ring buffer.
- **Stretcher placement:** Rubber Band in real-time mode runs in the callback, with a pre-allocated max block size. If CPU budget is a concern (R3 "finer" quality), add an intermediate "DSP thread" that renders ahead into an output ring of about 50 ms. That trades a little latency on parameter changes for xrun safety. Make this switchable.
- **Parameter changes:** use a lock-free triple buffer of `Params`. The callback picks up the latest value per block and smooths gain/EQ to avoid zipper noise. Seek and loop wrap are executed by the callback, which then calls `stretcher.reset()` with a short crossfade.
- **Position:** an `AtomicU64` of source frames, published by the callback. The control thread throttles it into `Event::Position`.

## 5. Monorepo layout

```
asd/                          # working name; final name TBD by naming agent
├── Cargo.toml                # [workspace], shared lints, profile.release lto
├── rust-toolchain.toml
├── LICENSE                   # GPL-3.0-or-later (Rubber Band is GPL)
├── README.md  CONTRIBUTING.md  CHANGELOG.md
├── crates/
│   ├── asd-types/
│   ├── asd-decode/
│   ├── asd-dsp/
│   │   ├── src/{chain.rs, stretch/{mod.rs, rubberband.rs, signalsmith.rs}, eq.rs, karaoke.rs}
│   │   └── benches/
│   ├── asd-audio-out/
│   ├── asd-analysis/
│   ├── asd-session/
│   │   ├── src/{model.rs, store.rs, hash.rs, migrate/}
│   │   └── schema/session.v1.schema.json
│   ├── asd-engine/
│   │   └── src/{lib.rs, command.rs, event.rs, state.rs, control.rs, rt.rs}
│   ├── asd-render/
│   └── asd-config/
├── apps/
│   ├── asd-cli/              # binary `asd`
│   └── asd-gui/              # binary `asd-gui`; assets/, i18n/
├── third_party/              # vendored rubberband (optional, feature `vendored`)
├── tests/
│   ├── fixtures/             # small CC0 audio clips + golden renders
│   └── integration/          # render golden-file tests, session migration tests
├── docs/
│   ├── architecture.md  session-format.md  cli.md
│   └── adr/                  # architecture decision records
├── packaging/
│   ├── flatpak/  appimage/  debian/  aur/
│   └── desktop/asd.desktop, icons/, metainfo.xml
├── xtask/                    # cargo xtask: dist, fixtures, schema-gen
└── .github/workflows/        # ci.yml (fmt, clippy, test, linux/mac/win), release.yml
```

[C++ equivalent: `libs/` with one CMake target each, `apps/`, CMakePresets.json, vcpkg/Conan manifest, Catch2 tests. The tree shape is the same.]

## Key decisions to confirm with other teams
1. Decode the full song to RAM (recommended) or always stream.
2. Run the stretcher in the callback or on a render-ahead DSP thread (recommend making it configurable, defaulting to the callback with R2 and to the DSP thread with R3).
3. Default session storage: central store keyed by hash, with optional sidecar.
4. The GUI toolkit choice affects only `apps/asd-gui`, because the engine API is toolkit-neutral.
