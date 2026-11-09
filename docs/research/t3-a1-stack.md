# T3-A1: Language and Stack Choice

**Recommendation: Rust core + CLI (clap) + egui/eframe GUI.**
**Runner-up: Rust core + GTK4/libadwaita (gtk-rs).** The core and CLI are the same in both, so we can change the GUI later without touching the engine.
**Best non-Rust option: C++ core + Qt 6/QML.**

## 1. What the stack has to do

- **Real-time audio thread.** It pulls decoded PCM through Rubber Band (time-stretch and pitch shift), then through EQ and loop logic, to the audio device. The callback must never allocate, lock or do I/O.
- **Decoding** of MP3/AAC/FLAC/WAV/OGG/ALAC, plus video files (for the audio track) in later versions.
- **Offline render path** for export and for the CLI. It runs the same DSP chain faster than real time.
- **GUI with a custom waveform.** It needs a peak pyramid (mipmaps), smooth zoom and scroll, a 60fps playhead, loop markers you can drag, and A-B handles.
- **Linux first.** That means Wayland, HiDPI, portal file dialogs and MPRIS media keys. macOS and Windows come later.
- **Mostly written by AI agents**, with one human owner reviewing. Compiler strictness, test ergonomics and a simple build are therefore very important.

## 2. Candidates

### (a) Rust core + clap CLI + Rust GUI (egui / iced / Slint / Tauri)

**Audio and bindings**
- Rubber Band: write our own small `-sys` crate. Run bindgen on `rubberband-c.h`; the C API is about 30 functions. Wrap it in a safe `Stretcher` type. The existing community crates are thin, so writing our own (about 300 LOC) is lower risk.
- Decoding: Symphonia, pure Rust, covering MP3, AAC-LC, FLAC, WAV, Vorbis and ALAC. FFmpeg (`ffmpeg-next`) is an optional cargo feature for exotic formats and video containers.
- Output: cpal, which supports ALSA, PulseAudio/PipeWire through ALSA, JACK, CoreAudio and WASAPI.

**Real-time safety**
- This is the strongest option here. `Send`/`Sync` checks thread-sharing at compile time.
- `rtrb` gives lock-free SPSC queues for commands and meters. `arc-swap`/`basedrop` hand off parameter and buffer swaps.
- `assert_no_alloc` can make any allocation in the callback panic during tests.

**GUI sub-options**
- **egui (eframe):** immediate mode, so "draw the waveform and playhead every frame" is the natural model.
  - `Painter` meshes or a wgpu paint callback handle about a million peak segments easily.
  - Runs on winit with Wayland and X11 and handles HiDPI scale.
  - `rfd` gives XDG-portal file dialogs. `souvlaki` gives MPRIS on Linux, MPNowPlaying on macOS and SMTC on Windows from one API. AccessKit provides accessibility.
  - It looks non-native, which is acceptable: the original ASD is not native-looking either.
  - Testing: `egui_kittest` drives the UI headlessly through AccessKit queries and supports snapshot images.
- **iced:** clean Elm architecture and a decent `Canvas`. The API still changes between releases and the docs are thinner, so agents trip on version drift.
- **Slint:** looks polished and has a good declarative DSL. Custom high-density drawing is awkward: you end up rendering to an image or using Path elements. Its licensing (GPL, royalty-free or commercial) is fine.
- **Tauri:** web UI with canvas/WebGL. On Linux it runs on WebKitGTK, whose canvas performance and Wayland/compositing quirks are the weakest link for a 60fps waveform. It also adds a JS toolchain and an IPC boundary for the playhead position. Not recommended.

### (b) C++ with JUCE (GPL) for everything

**Strengths**
- Best-in-class audio plumbing: AudioDeviceManager, AudioFormatReader, and `juce::dsp` for EQ.
- Mature real-time idioms, and Rubber Band links directly through its C++ API.
- A single framework covers GUI, CLI (`ConsoleApplication`) and plugins (VST3/AU later, if wanted).

**Weaknesses**
- **Linux desktop integration.** JUCE still runs as an X11 client (on Wayland it goes through XWayland). HiDPI on Linux is fractional-scale-fragile. File dialogs fall back to zenity/kdialog rather than portals. There is no MPRIS, so we would hand-roll it over D-Bus.
- **Build.** The CMake + JUCE module system works, but agents produce more build breakage there.
- **Memory safety.** C++ memory and threading bugs are caught only at runtime (ASan/TSan), not at compile time.
- **Licensing.** The licence is fine for a GPL project. Note that JUCE 8's GPL option is AGPLv3, so the whole project's licence would effectively have to be AGPLv3-compatible.

### (c) C++ core + Qt 6/QML GUI

**Strengths**
- Best Linux integration of all options: native Wayland, proper fractional HiDPI, portal dialogs, and QtDBus for MPRIS.
- A custom `QQuickItem` with scene-graph geometry (or `QQuickPaintedItem`) renders smooth waveforms.
- Excellent macOS/Windows ports through windeployqt/macdeployqt.

**Weaknesses**
- Qt Multimedia is unsuitable for low-latency DSP, so audio output needs miniaudio or PortAudio and decoding needs FFmpeg directly. Qt contributes only the GUI.
- Two languages (C++ and QML/JS) plus moc and CMake add surface area for agents.
- Memory and thread safety again rely on sanitizers.
- QtTest is adequate but more cumbersome than `cargo test`.

### (d) Rust core + GTK4/libadwaita (gtk-rs)

**Strengths**
- Same core as (a), so it keeps all of Rust's audio advantages.
- GTK4 gives the most "native Linux" result: libadwaita styling, native Wayland, fractional scaling, `GtkFileDialog` via portals, and MPRIS through `mpris-server`/zbus.
- The waveform is a custom widget using `snapshot()` (GSK, GPU-backed) driven by `add_tick_callback` on the frame clock, which gives correct vsync-locked 60fps or higher.

**Weaknesses**
- gtk-rs subclassing (GObject boilerplate, `glib::clone!`, refcell juggling) is verbose. Agents get it wrong more often than egui code.
- macOS/Windows builds work but look foreign and need bundling of the GTK runtime (gvsbuild/MSYS2 on Windows, a hand-built `.app` on macOS). Libadwaita on those platforms is off-idiom.
- GUI testing is weak: there are no good headless widget-test tools.

## 3. Scored comparison

Scores are 1-5 (5 = best). Weights reflect project priorities.

| Criterion (weight) | (a) Rust + egui | (a') Rust + iced | (a'') Rust + Slint | (a''') Rust + Tauri | (b) JUCE | (c) C++ + Qt/QML | (d) Rust + GTK4 |
|---|---|---|---|---|---|---|---|
| Real-time audio safety (3) | 5 | 5 | 5 | 5 | 4 | 3 | 5 |
| Bindings: Rubber Band / decode / output (2) | 4 | 4 | 4 | 4 | 5 | 4 | 4 |
| Custom waveform, 60fps, zoom (3) | 5 | 4 | 3 | 3 | 4 | 4 | 5 |
| Linux integration: Wayland, HiDPI, dialogs, MPRIS (2) | 4 | 3 | 4 | 3 | 2 | 5 | 5 |
| macOS/Windows portability (2) | 5 | 4 | 5 | 4 | 5 | 5 | 2 |
| Build and packaging simplicity (2) | 5 | 5 | 4 | 3 | 3 | 3 | 3 |
| AI-agent productivity (3) | 5 | 3 | 3 | 4 | 3 | 3 | 3 |
| Testing story: core + GUI (2) | 5 | 4 | 4 | 3 | 3 | 3 | 3 |
| **Weighted total (max 95)** | **91** | **76** | **75** | **70** | **69** | **70** | **73** |

**What drives the scores**
- **Real-time safety.** Rust's type system blocks data races at compile time. JUCE has strong conventions but they are only enforced by review. The Qt option has no RT framework of its own.
- **AI-agent productivity.** Agents fix their own errors quickly when `cargo check`/`clippy` report them precisely. Immediate-mode egui code is short and local, with no callback graphs or object lifetimes, so it suits agents best. gtk-rs and QML are the opposite. JUCE is well known but C++ build errors and UB are costly to iterate on.
- **Packaging.**
  - Rust + egui ships as one static-ish binary that links only libc, the ALSA/Pulse/JACK libraries and librubberband. Rubber Band can be vendored and statically compiled through the `cc` crate, which also removes the distro dependency.
  - On Linux the binary maps straightforwardly to AppImage/Flatpak/.deb (`cargo-deb`, `cargo-appimage`, Flatpak manifest). On macOS/Windows it becomes a `.app`/MSI via `cargo-bundle`/`cargo-wix`.
  - Qt and GTK need runtime bundling. JUCE needs CMake plus the module tree.

## 4. Recommendation: Rust workspace with an egui GUI

**Proposed layout**
```
crates/
  asd-dsp/      # Rubber Band wrapper (rubberband-sys vendored), EQ biquads, loop/crossfade, meters
  asd-decode/   # Symphonia front-end; optional `ffmpeg` feature
  asd-engine/   # transport, RT callback (cpal), command/event queues, offline render
  asd-peaks/    # waveform peak pyramid builder + cache
  asd-cli/      # clap: render/export, info, play (TUI optional), batch
  asd-gui/      # eframe/egui app, waveform widget, souvlaki MPRIS, rfd dialogs
```

**Why this wins**
1. **One engine, two front-ends.** The engine is a plain library and is not tied to any GUI framework. The CLI is a thin clap binary over `asd-engine::render()`/`play()`. The offline render path is the same code the GUI uses for export, so CLI tests also test GUI export.
2. **Real-time safety is enforceable, not aspirational.**
   - The audio callback owns its state.
   - The GUI sends `Command` enums over `rtrb`, and the engine publishes playhead and meters through atomics.
   - `assert_no_alloc` runs in CI.
   - Rubber Band's own allocation happens at `setTimeRatio`/construction. We confine construction to the control thread and set ratios in the RT thread, which the RB real-time mode allows.
3. **The waveform widget is easy and fast in egui.**
   - Draw from the peak pyramid level nearest the zoom. That is at most about 2 vertices per pixel column, so a few thousand triangles a frame, trivially 60fps or higher.
   - Request repaint only while playing or dragging, which keeps idle CPU near zero.
   - The playhead reads an `AtomicU64` sample position and interpolates by wall clock for smoothness between audio callbacks.
4. **Agent-friendly testing pyramid.**
   - Unit tests on DSP with golden files and tolerance comparisons.
   - Property tests (proptest) on loop and seek math.
   - Offline-render integration tests with no audio device needed. A null cpal backend runs in CI.
   - `egui_kittest` UI tests plus snapshot images.
   - CLI tests with `assert_cmd`.
   - All of it runs as `cargo test` in a headless container.
5. **Portability comes almost free.** cpal, winit, rfd and souvlaki already abstract all three OSes. The Linux-only work is limited to packaging.

**Known risks and mitigations**
- **Non-native look on GNOME/KDE.** Apply a careful custom theme and respect the system dark/light setting (eframe exposes it). If the owner insists on native GNOME later, the core is untouched and only `asd-gui` would be rewritten in GTK4 (the runner-up).
- **Symphonia gaps** (some AAC-HE, WMA, video containers). Add `--features ffmpeg`, plus a CLI fallback that shells out to an `ffmpeg` binary.
- **Rubber Band licensing.** It is GPLv2+, which is compatible as long as the project is GPL. Vendoring the R3 "finer" engine source also guarantees a consistent version across distros.
- **cpal on PipeWire.** It goes through the ALSA compat layer. Latency is fine for a practice tool, and its JACK backend is available for pro users.
- **egui accessibility/IME** is less mature than GTK/Qt. It is acceptable for v1, and AccessKit coverage keeps improving.

## 5. Runner-up: Rust + GTK4/libadwaita

The runner-up is chosen as a *fallback*, not by raw score. iced and Slint score slightly higher on paper, but egui's main weakness (a non-native look) is shared by iced and Slint and is the one thing GTK4 fixes. If egui disappoints, switching to another immediate- or retained-mode Rust toolkit gains little.

Choose it if first-class GNOME nativeness matters more than cross-platform parity and agent velocity. Its advantages are a native look, portals and frame-clock-perfect animation. It keeps the same Rust engine, but GUI code becomes more verbose, harder to test, and weaker on macOS/Windows.

Among C++ options, **Qt 6/QML** beats JUCE for this app. Linux integration (Wayland, portals, MPRIS) matters more here than JUCE's audio conveniences, which Rust crates already cover. JUCE would only be the right call if a VST3/AU plugin version became a goal.
