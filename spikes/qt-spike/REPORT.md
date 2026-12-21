<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Qt 6 spike S0: report (2026-12-21)

Plan: `docs/research/qt6-rewrite-plan.md` §3 (waveform, pass bar), §9 (S1 to S7), §10 (O1 to O4).
Machine: i7-8650U laptop, Intel UHD 620, NixOS, swayfx (Wayland), 1920x1080 at 60 Hz, scale 1.
Stack: Qt 6.12.0 (nixpkgs pin of the root flake), cxx-qt / cxx-qt-build / cxx-qt-lib 0.10.0,
cxx 1.0.206, rustc 1.99.1.

## Layout

| File | What |
|---|---|
| `flake.nix` | Spike dev shell: root nixpkgs pin, Qt 6 + KDE style packages, `qt6.env` qmake, mesa/lavapipe, pinned DejaVu font |
| `build.rs` | `CxxQtBuilder::new_qml_module("org.lento.spike")`, two bridges, one hand-written C++ item |
| `src/bridge.rs` | S2 `Backend` QObject: 2 properties, invokable `startWork`, signal `workDone`, worker via `CxxQtThread` |
| `src/wave.rs` | plain `cxx::bridge`: the C++ item calls `wave_fill()` (Rust pyramid columns) |
| `src/peaks.rs` | copy of the egui spike's toolkit-free pyramid (ADR 0004) |
| `cpp/waveformitem.{h,cpp}` | S3 `WaveformItem` (`QQuickItem` + 2 `QSGGeometryNode` triangle strips), auto zoom run, stats |
| `qml/main.qml` | window, button/labels (S2), waveform with QML playhead + loop overlay |
| `shot.sh`, `pixdiff.py` | S5 headless screenshot twice + pixel diff |

Run modes (`nix develop -c ./target/release/qt-spike <mode>`): none (interactive), `zoom`, `s2`,
`a11y`, `shot <png>`. Qt logs go to journald unless `QT_LOGGING_TO_CONSOLE=1` (or
`QT_FORCE_STDERR_LOGGING=1`) is set.

## Results

### S1 build with Cargo alone: PASS (time: see below)

- `cargo build --release` in the spike's `nix develop` builds and links everything; no CMake.
- Two nix fixes were needed (both in `flake.nix`, needed in the root flake for Q1 too):
  1. `qt6.qtbase`'s `qmake` only reports qtbase's prefix, so cxx-qt-build cannot find the
     `.prl` files of Quick / QuickControls2 (`Could not find a prl path for Qt module`).
     Fix: `QMAKE=${qt6.env "…" [qtbase qtdeclarative qtwayland qtsvg]}/bin/qmake`.
  2. qtbase's setup hook exports `QMAKE` itself, so it must be overridden in `shellHook`.
- cxx-qt 0.10 no longer camel-cases names: QML sees `start_work` unless the bridge says
  `#[cxx_name = "startWork"]`.
- A hand-written C++ header must be included by the generated path
  (`qt-spike/cpp/waveformitem.h`), else it is compiled twice (`redefinition of class`).
- Clean release build time: TIMES

### S2 QObject + worker thread: PASS

- `Backend` has properties `counter` (i32) and `status` (QString), invokable `startWork(n)`,
  signal `workDone(total)`; implements `cxx_qt::Threading`.
- `startWork(2000)` spawns a std thread that does some work and posts 2000 closures with
  `qt_thread.queue(...)`, each incrementing `counter` on the Qt thread, then one that sets
  `status` and emits `workDone`. `qt-spike s2` exits 0 only if `workDone` arrives with
  total = counter = 2000.
- 3 of 3 runs passed, about 2 s each including the 1.5 s song render; no deadlock.
- Hand-written `unsafe`: **2 lines** (`unsafe extern "C++"` in `bridge.rs` for the QString
  include, and in `wave.rs` for `register_waveform_item`). No `unsafe` blocks; the bar is ≤ 20.

### S3 WaveformItem, 8 s zoom run: SEE TABLE

Method (same run as ADR 0004 / `spikes/egui-waveform/src/main.rs`): synthetic 10-minute 48 kHz
stereo song in RAM, pyramid filled by a background thread; window 1920 physical px x 420
logical px (fixed size so sway floats it); over 8 s the view zooms exponentially from 600 s to
0.2 s around a moving playhead, an A-B loop (QML Rectangle) appears after 1 s, the playhead is a
QML Rectangle bound to the item's properties. A QML `FrameAnimation` calls `WaveformItem::tick()`
once per frame (GUI thread); `updatePolish()` fills one column per physical pixel through the
Rust `wave_fill()`; `updatePaintNode()` copies them into 2 triangle-strip nodes (2 vertices per
column, `StreamPattern`, no per-frame allocation once the width is stable). Frame interval =
differences of `QQuickWindow::frameSwapped` timestamps (render thread). "GUI thread per frame" =
tick + `updatePolish`. `updatePaintNode` (GUI blocked) was ≤ 0.07 ms in every run.

TABLE

Notes:
- `tick()` (FrameAnimation, GUI thread) intervals match the frameSwapped ones within 0.1 ms p99.
- Earlier runs (`QSG_RENDER_LOOP` threaded, Wayland, before the fixed-size window and partly
  while other builds ran on the host) gave p99 19.6 to 21.4 ms with 0 frames over 25 ms:
  timing jitter around vsync, not dropped frames.
- The first version drove the run from `afterAnimating` + `window()->update()`; the threaded
  loop then rendered only 9 frames in 8 s. Per-frame ticks must come from an animation
  (`FrameAnimation`) or a running animation driver (relevant for Q2's `FrameTick`).
- Not done: `DrawLineStrip` mode below 1 frame per px (the 200 ms limit is above it at
  1920 px).

### S4 accessibility: AUTOMATED PART PASS, manual part NOT RUN

- `qt-spike a11y` (any platform, also `offscreen`) queries `QAccessible::queryAccessibleInterface`
  for the C++ item with QML `Accessible.role: Accessible.Slider`, `name`, `description`,
  `focusable`: prints `role=51 (Slider) name="Waveform" description="Song overview, view
  600.0 s" focusable=1 parentRole=10 (Client)`. So the attached `Accessible` properties work on
  a custom C++ `QQuickItem`, and a `QAccessible` unit test is straightforward.
- Manual: Accerciser / Orca on GNOME and KDE (steps below).

### S5 headless software screenshot: PASS on host; vps: VPS

- Qt's `offscreen` platform forces the `software` scene-graph backend, which **does not draw
  `QSGGeometryNode`s**: the waveform is blank there (labels and button render). So snapshot
  tests that include the waveform need the RHI path.
- Working setup (`shot.sh`): `xvfb-run` + `QT_QPA_PLATFORM=xcb` + `QSG_RHI_BACKEND=vulkan` +
  `VK_DRIVER_FILES=$LAVAPIPE_ICD` (lavapipe, CPU), pinned font via `FONTCONFIG_FILE` (DejaVu
  only), style Fusion, pyramid complete before the window opens; `grabToImage` of the root
  layout, 1920x420.
- Host, twice: HOSTDIFF
- Host vs vps: VPSDIFF

### S6 aqtinstall bundle in debian:12: NOT RUN (manual / large download)

### S7 native styles: PARTIAL

- In the nix shell under Xvfb, `QT_QUICK_CONTROLS_STYLE=org.kde.desktop` (qqc2-desktop-style)
  and `org.kde.breeze` (qqc2-breeze-style) both load and render the window; Fusion too.
- nix gotchas: `kdePackages.kirigami` is a wrapper without `lib/`; its QML module is in
  `kirigami.unwrapped`. `org.kde.breeze` also needs `kdePackages.kguiaddons`.
- With the host's D-Bus session the `org.kde.desktop` run hung until the timeout (without
  D-Bus it loaded); not investigated. Also: the spike keeps running after a QML load error;
  Q1 must exit with an error code when the root object fails to load.
- Not run: system-Qt KDE session, GNOME dark mode with Fusion + palette, bundling breeze.

## Manual steps for the owner

S4 (about 20 min per desktop, GNOME and KDE):
1. `cd spikes/qt-spike && nix develop -c cargo build --release`.
2. Start Accerciser (`nix run nixpkgs#accerciser`), then `nix develop -c ./target/release/qt-spike`.
3. In Accerciser find "Lento Qt spike" > ... > "Waveform": role slider, description
   "Song overview, view 600.0 s". Press Tab into the waveform: focus event shown.
4. Start Orca (`orca`), Tab to the waveform: Orca should say "Waveform, slider".

S6 (needs Docker or Podman, about 2 GB download):
1. In `ubuntu:22.04`: `pip install aqtinstall && aqt install-qt linux desktop 6.8.3 linux_gcc_64 -m qtwaylandcompositor` (plus `qtshadertools` if needed);
   build the spike with `QMAKE=<qt>/bin/qmake cargo build --release` (Rust from rustup);
   copy `lib/`, `plugins/` (platforms, wayland*, xcbglintegrations, imageformats), `qml/`
   (QtQuick, QtQuick/Controls/Fusion, Layouts) next to the binary, `RPATH=$ORIGIN/lib`.
2. Run the tarball in `debian:12` with the host's X11 socket and with the Wayland socket;
   open a file dialog through the portal (needs a small QML `FileDialog` added to the spike).
3. Record the tarball size (`du -sh`, `tar czf | wc -c`).

S7:
1. KDE Plasma (system Qt, e.g. a Fedora KDE or Kubuntu live USB): build against system Qt,
   run with `QT_QUICK_CONTROLS_STYLE=org.kde.desktop`; check the button follows the colour
   scheme.
2. GNOME (dark mode on): run with Fusion; check whether the palette follows dark mode (Qt
   6.5+ reads the portal colour scheme); note what does not.
3. Bundling `qqc2-breeze-style`: list its runtime deps (`kirigami`, `kguiaddons`,
   `kcolorscheme`…) and their sizes for the tarball.

## Recommendation

REC
