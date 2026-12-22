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

### S1 build with Cargo alone: PASS; clean build ≤ 3 min on the vps: FAIL cold, PASS with a warm sccache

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
- **No-op rebuild fixed** (was 47 s on the vps, 11 s on the host): cxx-qt-build's default
  `crate_include_root` is the whole crate dir, and it prints `cargo::rerun-if-changed=<crate>/`.
  Cargo scans a directory recursively, `target/` included, so every build left a newer file
  behind and the next one re-ran the spike's build script (moc, qmlcachegen, our C++) and
  relinked (`Dirty qt-spike: the file `` has changed`). Fix: `.crate_include_root(Some("cpp"))`
  in `build.rs`, headers included as `qt-spike/<name>.h`. Now no-op 0.13 s (host) / 0.4 s
  (vps; plus about 20 s for `nix develop -c` itself to evaluate the shell).
- Clean release builds, fresh target dir, `cargo build --timings` (session 2, 2026-12-21):

| Machine | Variant | Clean build | cxx-qt-lib build script | Rest (cxx, syn, serde, our crate, link) |
|---|---|---|---|---|
| vps (4 cores) | no cache | **569 s** (9m29s) | 503 s | ~65 s wall |
| vps | sccache cold (empty cache) | 650 s | | +14 % cache-write overhead |
| vps | **sccache warm** | **142 s** (2m22s) | | 288 of 288 C/C++ and 44 Rust hits |
| host (8 threads, idle) | no cache | 243 s | 216 s | ~27 s wall |
| host | cxx-qt-lib `-O1`, no debug info | 198 s | 171 s | (committed in `Cargo.toml`) |

  Other units on the vps: touching the C++ item 29 s, a cxx-qt bridge about 30 s.
- Where the time goes: **cxx-qt-lib's build script is 88 % of a clean build**. It compiles
  264 C++ translation units (cxx and cxx-qt glue plus moc output for each wrapped Qt type in
  the `qt_gui`/`qt_qml`/`qt_quickcontrols` features we enable; there is no finer selection),
  each parsing the Qt headers, about 6 CPU-s each. The Qt-independent Rust deps (syn, serde,
  cxx-gen…) take 76 CPU-s in total and are mostly shared with the workspace already. Lowering
  the optimisation level helps only 20 %: it is header parsing, which only a cache (or
  precompiled headers, which cxx-qt-build does not offer) removes.
- Verdict against the bar (≤ 3 min extra over the workspace on the vps): cold, the Qt layer
  adds about 530 s: FAIL (about 450 s expected with the `-O1` override, not measured on the
  vps). With a warm sccache the whole spike builds in 142 s, the Qt layer included: PASS. The
  root flake already sets `RUSTC_WRAPPER=sccache`, and the `cc` crate picks it up for the C++
  as well, so on dev machines (shared cache across worktrees) the cost is paid once per
  Qt/cxx-qt/flags version. CI needs a persisted sccache dir (or a cached `target/`) keyed on
  `Cargo.lock` + the Qt store path; a cold CI run pays ~10 min once per key.
- Build env note: the spike shell also carries the KDE style packages (S7), whose `-dev`
  outputs add about 100 `-isystem` dirs to every C++ compile; Q1's root flake should keep
  them out of the build env (runtime only).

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

### S5 headless software screenshot: PASS (host and vps, each pair ≤ 0.0014 %)

Cause of the earlier host vs vps 1.87 %: not the pyramid or timing but the desktop. The host
shell exports `QT_QPA_PLATFORMTHEME=qt5ct`, so the host shot had a dark button, a different
label colour and a different font size; the taller top row moved the waveform down a few px,
which showed up as edges across the whole width. Fixes (`shot.sh`, `qml/main.qml`):
- `shot.sh` drops the session's theme/scale/DPI variables (`QT_QPA_PLATFORMTHEME`,
  `QT_STYLE_OVERRIDE`, `QT_SCALE_FACTOR`, `QT_FONT_DPI`, `XDG_CURRENT_DESKTOP`, …), uses an
  empty `XDG_CONFIG_HOME` and Xvfb `-dpi 96`;
- in `shot` mode the window is a fixed 1920x420, font DejaVu Sans 13 px (pinned
  `FONTCONFIG_FILE`), a fixed light palette, Fusion style;
- the grab happens after 10 rendered frames (`FrameAnimation.currentFrame`), not a 500 ms timer;
  the pyramid is complete before the window opens and nothing animates.

2 x `shot.sh` (2 shots each) on the host and on the vps, all 28 pairs (8 shots) with
`pixdiff.py`: **0 to 11 differing pixels of 806,400 (≤ 0.0014 %, max channel delta 3)**, bar
0.01 %. Host vs vps is bit-identical in 2 of 16 cross pairs (same SHA-256); the residue is
the same few anti-aliased pixels flipping between runs on both machines (lavapipe threads).
So pixel snapshots with a ~0.01 % tolerance work across machines; no structural fallback
needed.

Host-only notes from session 1:

- Qt's `offscreen` platform forces the `software` scene-graph backend, which **does not draw
  `QSGGeometryNode`s**: the waveform is blank there (labels and button render). So snapshot
  tests that include the waveform need the RHI path.
- Working setup (`shot.sh`): `xvfb-run` + `QT_QPA_PLATFORM=xcb` + `QSG_RHI_BACKEND=vulkan` +
  `VK_DRIVER_FILES=$LAVAPIPE_ICD` (lavapipe, CPU), pinned font via `FONTCONFIG_FILE` (DejaVu
  only), style Fusion, pyramid complete before the window opens; `grabToImage` of the root
  layout, 1920x420.
- Host, twice: 10 of 806400 pixels differ (0.0012 %, max channel delta 4): within the ≤ 0.01 % bar, not bit-identical (lavapipe threads).

### S6 aqtinstall bundle in debian:12: PASS (a, b, c); portal FileDialog not run

Run 2026-12-22 on the vps with `s6-bundle.sh all` (commands and fixes are in that script; Q17 can reuse it).
- **No real container.** Podman (nix, rootless) installs, but the vps has no `newuidmap`/`newgidmap`
  (no setuid helper without sudo), so it can map one id only and cannot start a container (`devpts`
  mount fails). Podman (`unshare -Urm`, vfs, `ignore_chown_errors`) only pulls and exports
  `ubuntu:22.04` and `debian:12`; "containers" are bubblewrap sandboxes (uid 0, own rootfs) over those
  trees (`APT::Sandbox::User=root`; run `dpkg --configure -a` after apt, its log chown fails).
- Build (ubuntu:22.04, aqt Qt 6.8.3 gcc_64 + `-m qtshadertools`, rustup stable): 377 s cold
  (Qt download 45 s, cargo release 272 s); 72 s with Qt and target cached.
- Bundle: **141 MB** (`du -sh`), **54.0 MB** tarball (`tar czf - | wc -c` = 53,971,607). Contents:
  binary, `lib/` (Qt libs, no cmake/pkgconfig), `plugins/` (platforms, xcbglintegrations, imageformats,
  platforminputcontexts, wayland-*, iconengines, tls), `qml/` (QtQuick incl. Controls Fusion/Basic,
  Layouts, Dialogs; other styles dropped), `qt.conf`; `RPATH=$ORIGIN/lib` (patchelf). No launcher needed.
- Run in clean `debian:12` (software scenegraph, `QT_QUICK_BACKEND=software`, `qt-spike shot`):
  - (a) `QT_QPA_PLATFORM=offscreen`: PASS. (b) xcb under `xvfb-run`: PASS.
  - (c) wayland under `weston --backend=headless-backend.so` (Debian 12's weston 10 spells it so): PASS.
  - Screenshots (1920x420) show the Fusion button and text; the waveform item is not drawn: the
    software backend has no custom geometry nodes. Waveform rendering must be checked with the GL/Vulkan
    RHI, not here (S5 covers it under lavapipe).
- **Missing libs on bare `debian:12`** (ldd over binary + all plugins). Packages to install:
  `libxkbcommon-x11-0 libxkbcommon0 libxcb-cursor0 libxcb-icccm4 libxcb-image0 libxcb-keysyms1
  libxcb-render-util0 libxcb-shape0 libxcb-randr0 libxcb-sync1 libxcb-xfixes0 libxcb-xkb1 libxcb-glx0
  libxcb-shm0 libxcb-render0 libx11-6 libx11-xcb1 libegl1 libgl1 libgbm1 libdrm2 libfontconfig1
  libfreetype6 libglib2.0-0 libdbus-1-3 libgssapi-krb5-2 libwayland-client0 libwayland-cursor0
  libwayland-egl1 fonts-dejavu-core`. A desktop install has all of them except possibly
  `libxcb-cursor0` and `libgssapi-krb5-2` (QtNetwork, hard `NEEDED`); Q17 should list them as deps.
- **Finding for Q17:** the spike's `main.qml` (`WaveformItem { activeFocusOnTab: true }`) does not load on
  Qt 6.8.3: `"WaveformItem.activeFocusOnTab" is not available in SpikeWave 255.255` (the spike was
  built on Qt 6.12). The runs above used `S6_NO_FOCUS_TAB=1` (script drops that line in its copy).
  The app needs either Qt >= the version that fixes this or `focusPolicy`/`Keys` focus handling instead;
  not investigated further.
- **Owner, on a real desktop (not run):** portal `FileDialog` (needs a session bus with
  xdg-desktop-portal and a QML `FileDialog`, not in the spike).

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

**Go cxx-qt + small C++ (O2), with a required build cache.** S2 passes clearly (2 lines of
hand-written `unsafe`, no deadlock); S3 passes 12 of 12 idle runs (Wayland and X11, dpr 1 and
1.5); S4's automated part passes (manual Orca/Accerciser check deferred by the owner); S5
pixel snapshots match across host and vps within 0.0014 %. S1 builds with Cargo alone, no-op
rebuilds are instant after the `crate_include_root` fix and incremental C++/bridge edits take
15 to 30 s. The one miss is the cold clean build: cxx-qt-lib's ~264 C++ units add about
530 s on the 4-core vps (bar 180 s). With sccache warm the whole spike builds in 142 s, so
the bar holds only with caching: Q1 must keep `RUSTC_WRAPPER=sccache` (root flake already
does) and give CI a persisted sccache keyed on `Cargo.lock` + Qt version, and accept ~10 min
for a cold-cache run. The C-ABI variant would not avoid this (any Qt binding compiles Qt
headers; cxx-qt-lib's breadth is the cost, the binding style is not); if the cold cost must
drop further, the lever is fewer cxx-qt-lib features or our own thin C++ wrappers instead of
cxx-qt-lib, not switching bindings.

Q1 notes: `qt6.env` qmake + `shellHook` override in the root flake; `kirigami.unwrapped` and
`kguiaddons` for the KDE styles; mesa + pinned font for snapshots; `#[cxx_name]` for every QML
name; exit non-zero when QML fails to load; drive per-frame work from `FrameAnimation`; route
Qt logs to stderr (`QT_FORCE_STDERR_LOGGING=1`) in tests; snapshot tests cannot use the
`offscreen` platform for the waveform; `crate_include_root(Some("cpp"))` (never the crate
dir) so Cargo does not scan `target/`; snapshots clear `QT_QPA_PLATFORMTHEME` & co. and pin
font, palette and size.
