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

### S1 build with Cargo alone: PASS on the host; build time bar: OPEN (vps queued)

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
- Host clean release build of the whole spike (cxx, cxx-qt*, qt-build-utils, moc,
  qmlcachegen, our C++ and Rust), `RUSTC_WRAPPER=` (no sccache), fresh target dir: **371 s**
  (load 4.8 at start from other agents' builds, so an upper bound). No-op rebuild 1 s; touching
  the C++ item 15 s; touching a cxx-qt bridge 20 s.
- vps (the bar, ≤ 3 min): the lock was held by another job (`m7/run2.sh`) for 35+ min, so the
  run is queued with `flock -w 7200 ~/vps.lock ~/qt-spike-s0/vps-s0.sh` (clean build time, then
  S5 shots); result in `vps:~/qt-spike-s0/vps-s0.log`.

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

### S3 WaveformItem, 8 s zoom run: PASS (idle re-run 2026-12-21)

Idle re-run (owner present, screen unlocked, load 1.0–1.2, no builds; `./s3-matrix.sh`, 2 runs
each): **12 of 12 pass.** Wayland threaded + basic render loop and X11 (xcb), dpr 1 and 1.5:
p99 frame interval 17.10–17.17 ms (bar ≤ 17.7), avg 60.0–60.7 fps (bar ≥ 55), GUI thread p99
0.52–0.66 ms (bar ≤ 2). Isolated misses only (max 30 ms, at most 1 frame > 25 ms per run). The
dpr 1.5 failures below were load, not the item.

Earlier runs under load (kept for reference):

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

Bar: p99 frame interval ≤ 17.7 ms, ≥ 55 fps average, GUI-thread CPU ≤ 2 ms per frame.
All 12 runs below were taken while other agents' `cargo xtask check` runs kept the host at load
12 to 14 (8 threads); the idle re-run (`s3-matrix.sh`) was cut off by swayidle locking and
powering off the screen (a hidden window gets no frame callbacks: 3 to 10 frames per run).

| dpr | platform / render loop | p99 interval (ms) run 1, 2 | avg fps | frames > 25 ms | GUI thread p99 (ms) |
|---|---|---|---|---|---|
| 1 | Wayland, threaded (default) | 17.03, 16.99 | 60.5 | 0, 0 | 0.71, 0.70 |
| 1 | Wayland, basic | 17.23, 17.05 | 60.4 | 0, 0 | 0.56, 0.65 |
| 1 | X11 (XWayland), threaded | 16.99, **21.84** | 60.2 | 0, 2 | 1.08, 1.12 |
| 1.5 | Wayland, threaded | 16.88, **24.14** | 60.5 | 0, 3 | 0.73, 1.36 |
| 1.5 | Wayland, basic | **22.27, 22.07** | 60.0 | 1, 0 | 1.28, 1.14 |
| 1.5 | X11 (XWayland), threaded | **22.56, 25.04** | 59.8 | 3, 5 | 1.11, 1.07 |

Same conditions, egui spike control run (idle host, same session): p99 17.01 ms, 1 to 2 frames
over 20 ms. Earlier Qt runs with other `QSG_RHI_BACKEND`s (Wayland, dpr 1, moderate load):
default (GL) 19.72, Vulkan 19.59, OpenGL 20.69 ms p99, all 60 fps, 0 to 1 frames over 25 ms.

Reading: average fps and GUI-thread cost pass everywhere (the Qt GUI thread does about 0.3 ms
per frame, columns included; `updatePaintNode` ≤ 0.07 ms). The p99 failures are 20 to 25 ms
intervals paired with short ones (the `<12 ms` count rises with them): presentation jitter
while the CPU is saturated, not work in the app. The dpr 1.5 rows need the idle re-run before
the bar can be called.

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

### S4 accessibility: AUTOMATED PART PASS; manual part deferred (owner 2026-12-21: accepted for the ADR, owner tests Accerciser/Orca later, before the GUI switch)

- `qt-spike a11y` (any platform, also `offscreen`) queries `QAccessible::queryAccessibleInterface`
  for the C++ item with QML `Accessible.role: Accessible.Slider`, `name`, `description`,
  `focusable`: prints `role=51 (Slider) name="Waveform" description="Song overview, view
  600.0 s" focusable=1 parentRole=10 (Client)`. So the attached `Accessible` properties work on
  a custom C++ `QQuickItem`, and a `QAccessible` unit test is straightforward.
- Manual: Accerciser / Orca on GNOME and KDE (steps below).

### S5 headless software screenshot: host PASS, vps PASS (each twice), host vs vps FAIL (1.87 %)

vps (2026-12-21): two shots differ in 9 of 806,400 pixels (0.0011 %). Host shot vs vps shot:
15,107 pixels (1.87 %, bar 0.01 %). The diff covers the label text ("view … s" differs) and
the waveform edges across the whole width, i.e. the *content* differs (state/pyramid data at
shot time), not anti-aliasing: next step is to make the shot state deterministic and compare
again before falling back to structural assertions.

S1 on the vps: clean release build of the spike **538 s** (bar: ≤ 180 s extra) → FAIL as is;
no-op rebuild 47 s (cxx-qt-build reruns?). Mitigation to test: sccache + a cached Qt/cxx-qt
layer, and check why a no-op rebuild is not ~1 s.

Host-only notes from session 1:

- Qt's `offscreen` platform forces the `software` scene-graph backend, which **does not draw
  `QSGGeometryNode`s**: the waveform is blank there (labels and button render). So snapshot
  tests that include the waveform need the RHI path.
- Working setup (`shot.sh`): `xvfb-run` + `QT_QPA_PLATFORM=xcb` + `QSG_RHI_BACKEND=vulkan` +
  `VK_DRIVER_FILES=$LAVAPIPE_ICD` (lavapipe, CPU), pinned font via `FONTCONFIG_FILE` (DejaVu
  only), style Fusion, pyramid complete before the window opens; `grabToImage` of the root
  layout, 1920x420.
- Host, twice: 10 of 806400 pixels differ (0.0012 %, max channel delta 4): within the ≤ 0.01 % bar, not bit-identical (lavapipe threads).
- Host vs vps: not run yet (queued vps job writes `~/qt-spike-s0/shots/shot{1,2}.png`; compare with `python3 pixdiff.py`).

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

S3 (10 min): unlock the screen, stop other builds, then
`cd spikes/qt-spike && nix develop -c ./s3-matrix.sh` (the spike window must stay visible);
paste the output into the S3 section. Optionally `RUNS=5`.

S1/S5 on the vps: when `vps:~/qt-spike-s0/vps-s0.log` shows `end`, copy the clean-build time
into S1 and run `scp vps:qt-spike-s0/shots/shot1.png /tmp/vps1.png && nix develop -c python3
pixdiff.py <host shot1.png> /tmp/vps1.png` (host shots: `./shot.sh /tmp/host`).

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

**Go cxx-qt + small C++ (O2), conditionally.** S2 passes clearly (2 lines of hand-written
`unsafe`, no deadlock), S1 builds with Cargo alone and incremental builds are 15 to 20 s, the
QSG waveform costs about 0.3 ms GUI time per frame and holds 60 fps, the `Accessible` attached
properties work on the C++ item, and headless lavapipe snapshots are stable. The C-ABI variant
would not change any open item: the remaining risks (frame jitter at dpr 1.5 under load, clean
build ≤ 3 min on the vps) are about Qt and the machine, not the binding. Before Q1: the owner's
idle S3 re-run and the vps build time; if the vps clean build is far over 3 min, cache the
cxx-qt crates (sccache already wraps cc on the host) rather than switch bindings.

Q1 notes: `qt6.env` qmake + `shellHook` override in the root flake; `kirigami.unwrapped` and
`kguiaddons` for the KDE styles; mesa + pinned font for snapshots; `#[cxx_name]` for every QML
name; exit non-zero when QML fails to load; drive per-frame work from `FrameAnimation`; route
Qt logs to stderr (`QT_FORCE_STDERR_LOGGING=1`) in tests; snapshot tests cannot use the
`offscreen` platform for the waveform.
