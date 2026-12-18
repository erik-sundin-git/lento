<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Qt 6 rewrite of `apps/gui`: plan (2026-12-18)

Decision input: owner decision 2026-12-18 to rewrite the GUI in Qt 6 for full native theming, M7 priority 1. Planning only: no code, no flake or Cargo change, no dependency added. Web facts are cited with the date read (2026-12-18); anything I could not confirm is marked **unverified** and becomes a spike item (section 9).

## 0. Summary of recommendations

| Topic | Recommendation |
|---|---|
| Binding | **cxx-qt** (KDAB), plus a small hand-written C++ layer (~500 lines) for the waveform `QQuickItem`, key filter and style bootstrap. |
| UI technology | **Qt Quick (QML) + Qt Quick Controls 2**, style chosen at run time (native desktop style with system Qt, Fusion + platform palette otherwise). Not Widgets. |
| Waveform | `QQuickItem` subclass with one `QSGGeometryNode` (triangle strip, flat colour); columns computed in `updatePolish()` from the existing `WaveSource`; playhead, A-B overlay and handles are plain QML items. |
| Text | Keep Fluent in `control::i18n`; expose it to QML as a `Tr` singleton. Do not move to Qt Linguist. |
| Release tarball | **Bundle Qt 6.8.x** (aqtinstall official binaries; a self-built minimal Qt only if size or glibc fails). Native theming exists only in system-Qt builds (Flatpak on the KDE runtime, distro packages, Nix). |
| Migration | New `apps/gui-qt` beside `apps/gui`; M7-08 and M7-10 UI land in Qt only; switch and delete egui once the parity checklist is green. |
| Size | Spike + ADR, then 19 issues in 4 waves, about 37 agent-sessions; 6 to 9 weeks of wall clock with the leader and team. |

Honest headline: "full native theming" is fully achievable on **KDE with system Qt**, partly on **GNOME** (palette, fonts, dark mode, portal dialogs; widget shapes will not be Adwaita), and not in the **bundled-Qt tarball** (palette and colour scheme only). Sections 2 and 7 explain why. The owner should confirm the goal with that in mind (O1).

## 1. Binding choice

Today: ~7,800 lines of src and ~5,100 of tests in `apps/gui` (egui 0.37). All toolkit-free logic is already in `lento-control` (ADR 0006), so the rewrite is a view layer over `control` plus a bridge to the engine.

| Option | Maturity, Qt 6 | Licence | FFI / unsafe surface | Build with cargo + nix |
|---|---|---|---|---|
| **cxx-qt** (KDAB) | Newest 0.10.0, published 2026-08-24 ([crates.io](https://crates.io/api/v1/crates/cxx-qt)). README: supports Qt 5.15 LTS and all Qt 6, CI on Linux, Windows, macOS, WebAssembly, but "early development and the API changes frequently" ([GitHub](https://github.com/KDAB/cxx-qt)). Core use case: QObject subclasses written in Rust, usable from QML. | MIT OR Apache-2.0 | Built on `cxx`. The bridge macro needs `unsafe extern "RustQt"` blocks (macro-level, not hand-written logic). `CxxQtThread` queues closures to the Qt thread. | Plain Cargo (`cxx-qt-build` finds Qt via `qmake`/`QMAKE`) or CMake calling Cargo (GitHub README). Needs a C++17 compiler and Qt dev packages in the dev shell. |
| **qmetaobject-rs** | README: "passively maintained as focus has shifted towards developing Slint"; "Requires Qt >= 5.8", Qt 6 not mentioned; partial scene-graph wrapper ([GitHub](https://github.com/woboq/qmetaobject-rs)). | MIT | Moderate. | cargo + qmake. |
| **ritual / rust-qt** | Qt 5 era; no Qt 6 support or recent releases as far as I know (**unverified**, not re-checked). | MIT/Apache | Large generated unsafe surface. | Heavy generator pipeline. |
| **Rust core + C++ Qt app over a C ABI** | Mature by construction (normal Qt). But the surface to expose is large (`View`, `Action`, `plan`, mixer, loops, trainer, export, i18n): hundreds of hand-written FFI functions, and the view layer becomes C++. | n/a | Largest hand-written FFI. | CMake drives Cargo (staticlib); `xtask check` must call CMake. |

**Recommendation: cxx-qt.** It is the only actively developed Rust binding with Qt 6 support; QML-facing QObjects are written in Rust, so `control` is called directly with no second FFI layer for our own types; permissive licence. The C-ABI shell is the fallback if the spike fails (section 9). Risk: cxx-qt's API moves between releases, so pin the version and upgrade on purpose. I found no confirmation that cxx-qt wraps `QSGNode` (**unverified**, spike S3), so the waveform item is C++ with a tiny `cxx` interface to Rust.

**Licences and the paid mobile app.**
- Qt is available as LGPL-3.0 (modules we need: Core, Gui, Qml, Quick, Quick Controls 2, DBus, Network), GPL, or commercial; nixpkgs lists qtbase as GPL-2.0+/LGPL-2.1+/LGPL-3.0+ (read 2026-12-18). A few modules (Charts, Data Visualization) are GPL-only: we use none. Lento is GPL-3.0-or-later, so Qt under LGPL-3 or GPL-3 is compatible; cxx-qt is MIT/Apache.
- Desktop tarball: dynamic linking satisfies LGPL (the user can replace the Qt libraries). Ship the LGPL text and a Qt source offer in `docs/legal` and the notices.
- Mobile (PLAN.md M8): the owner relicenses own code, so Lento's own Rust and QML can go into a paid app. Qt itself cannot be relicensed by the owner. On iOS Qt is linked statically, and LGPL-3 with App Store terms is widely held to be a problem, so an iOS app would probably need a **commercial Qt licence**; Android can stay LGPL with dynamic linking. This is **unverified legal reading**: get advice before M8, not now. The rewrite does not close the mobile door (QML runs on Qt for iOS/Android; `types`, `dsp`, `session`, `engine` are untouched) but adds a possible Qt licence cost to the mobile business case. Rubber Band (GPL) stays desktop-only.
- Qt lives only in `apps/gui-qt`: no new dependency in `types`, `dsp`, `session`, `engine` (M7 exit criterion).

## 2. UI technology and native theming

| Option | What it gives | Caveats |
|---|---|---|
| **Qt Widgets** | Real `QStyle`: Breeze on KDE, Fusion, Windows/macOS native styles, an Adwaita-qt style plugin on GNOME. Most native per platform. | cxx-qt is QObject/QML-centred; a Widgets UI is ~8k lines of hand-written C++, leaving Rust for the view layer. Poor fit for touch and the later mobile app. Adwaita-qt is a separate style plugin ([Arch wiki](https://wiki.archlinux.org/title/Consistent_look)); its maintenance state is **unverified**. |
| **Qt Quick + Controls 2 (recommended)** | Declarative UI, one code base for desktop and later mobile, fits cxx-qt, GPU scene graph for the waveform. Styles: Basic, Fusion (QML primitives, follows the palette), Material, Universal; in Qt 6 the Windows and macOS styles draw through `QStyle` ([Qt docs](https://doc.qt.io/qt-6.9/qtquickcontrols-changes-qt6.html)). | Native look depends on a style plugin (below). |

Coverage per desktop with Qt Quick:
- **KDE/Plasma:** `qqc2-desktop-style` (style "org.kde.desktop") draws controls with the app's `QStyle`, so it follows Breeze and the user's colour scheme ([KDE](https://github.com/KDE/qqc2-desktop-style)). It is a KDE Frameworks plugin built against the system Qt, so it works with **system Qt only**. `qqc2-breeze-style` is a pure-QML Breeze look that KDE recommends for platforms without Plasma ([KDE](https://github.com/KDE/qqc2-breeze-style)); it can be bundled but looks like Breeze everywhere, not native on GNOME.
- **GNOME:** I found no maintained Adwaita style for Qt Quick Controls (search 2026-12-18 found only QGnomePlatform, a platform theme that applies Adwaita colours through `QPalette` with `QT_QPA_PLATFORMTHEME=gnome`, and Adwaita-qt, a Widgets `QStyle`). Realistic target: Fusion-based style with the system palette, light/dark switching, system fonts, portal dialogs. That "follows the theme"; it is not Adwaita. Say so in the README.
- **macOS/Windows (later):** the `QStyle`-based native Controls styles; nothing extra before M8 packaging.

Plan: one thin `LentoStyle` QML layer (sizes, spacing, focus rings, waveform colours) used by all views. At start-up choose the Controls style: `org.kde.desktop` if loadable (system Qt on KDE), else `Fusion`; override with an optional `[gui] style` key. `theme.rs` (light, dark, high contrast, ui_scale) maps to the palette and the colour scheme; high contrast stays our own palette.

Trade-off: bundled Qt behaves the same everywhere but cannot load native plugins; system Qt is native but Qt versions vary (6.2 to 6.12 across distros). Hence section 7 recommends both builds.

## 3. The waveform

Evidence from ADR 0004: 60 fps held; `columns()` costs 0.1 ms (1920 px, 2 channels), 0.4 ms worst (raw PCM); mesh build + tessellation under 1 ms; the pyramid is lock-free (`AtomicU32` pairs, `valid_frames`). `control::wave::WaveSource::columns(view, width, out)` and `control::Viewport` already do all the maths toolkit-free.

| Option | Verdict |
|---|---|
| **`QQuickItem` + `QSGGeometryNode`** | **Recommended.** One node, `QSGGeometry` with 2 vertices per pixel column (min, max), `DrawTriangleStrip`, `QSGFlatColorMaterial`; ~4k vertices at 1920 px, re-uploaded per frame while playing or dragging. Items need `ItemHasContents`; nodes are built in `updatePaintNode()` on the render thread ([Qt scene graph](https://doc.qt.io/qt-6/qtquick-visualcanvas-scenegraph.html)). |
| `QQuickPaintedItem` + `QPainter` | Simple, but CPU raster plus a ~3 MB texture upload per frame. Debug fallback only. |
| Direct `QRhi` render pass | Overkill; weaker compatibility guarantees. |

Design:
1. `WaveformItem` (C++) owns no data; it points to a Rust `WaveModel` (cxx object) holding `WaveSource`, `Viewport`, loop state.
2. **Threading:** with the threaded render loop `updatePaintNode()` runs on the render thread while the GUI thread is blocked. Compute columns in `updatePolish()` (GUI thread, 0.1 to 0.4 ms) into a reused `Vec<(f32,f32)>`; `updatePaintNode()` only copies them into the vertex buffer. No lock, no per-frame allocation. The pyramid fill thread keeps writing through atomics as today.
3. Redraw: the frame tick (section 4) calls `update()` only while playing, dragging, zooming or while `valid_frames` changes (ADR 0004 item 6).
4. Columns per **physical** pixel (`width * devicePixelRatio`); fractional scaling is a spike item (ADR 0004 left it unmeasured).
5. Below 1 frame/px (`WaveColumns::Samples`) use a `DrawLineStrip` node in the same item.
6. **Playhead, A-B shading, loop handles, markers** are QML child items positioned from `Viewport` properties (seconds to x): cheap, styleable, accessible (`Accessible.role`). Playhead x comes from `PlayheadEstimator` each tick.
7. **Input:** QML pointer handlers: `DragHandler` on empty waveform creates a loop via `control::mouse`, a `DragHandler` per handle, `WheelHandler` for zoom around the cursor and pan, `PinchHandler` later. Handle hit slop in logical px as in `waveform.rs`. The ADR 0004 note (drag start about 0.1 s early) is a bug to fix, not to port.
8. The overview strip is a second `WaveformItem` in overview mode.

Spike pass bar: p99 frame interval ≤ 17.7 ms and ≥ 55 fps average over ADR 0004's 8 s zoom run on the same laptop; GUI-thread CPU ≤ 2 ms per frame; Wayland and X11; dpr 1 and 1.5.

## 4. Architecture

```
control (View, Action, plan, WaveSource, Viewport, mixer, trainer, i18n, gui_keys)  <- unchanged
   ^
apps/gui-qt/src   Rust: presenters = plain structs over control (testable without Qt)
                  + thin cxx-qt QObject wrappers (properties, invokables, signals)
apps/gui-qt/cpp   WaveformItem, KeyFilter, style bootstrap
apps/gui-qt/qml   views, LentoStyle, components
```

- **Unchanged:** `control`, `engine`, `session`, `config`, `render`, `stems`. The dependency rule holds; `apps/gui-qt` adds only Qt crates.
- **Rule for new code:** logic in plain-Rust presenters, QObject wrappers thin. This keeps most of the 5,100 lines of test intent runnable in plain `cargo test`.
- **Models:** a `PlayerModel` QObject (transport, position, speed, pitch, loop, status line) and list models (`QAbstractListModel` via cxx-qt) for markers, saved loops, playlist, stems, recent files, presets, wrapping `control` rows (`drawer`, `mixer::rows`, `playlist`, `slots`).
- **Polling at frame rate:** one `FrameTick` driven by the window's `frameSwapped` while playing or dragging (no `QTimer` jitter) and a 30 Hz timer when idle. Per tick on the GUI thread: `WaveSource::sync(&Engine)`, `engine.snapshot()` (lock-free), drain `Event`s with `try_recv`, update `PlayheadEstimator`, emit change signals only for fields that changed. Nothing blocks on or locks against the audio side (architecture.md section 2).
- **Commands:** `plan(&mut View, Action)` then `engine.send(Command)` (never blocks), as the egui app does.
- **Blocking work off the UI thread** (session save, `open_song`, config write, model download): one `worker` thread with a queue; results return through `CxxQtThread::queue` closures. Export and stem jobs have their own threads and progress handles: poll them in the tick.
- **Threads:** Qt main (GUI), Qt render, plus today's engine, `wave-fill`, `export`, stem and decode threads, plus the `worker`. The only data shared with the render thread is the column buffer handed over at the sync point.
- **i18n: keep Fluent (ADR 0010).** The CLI and terminal player use `control::i18n`; a second system (Qt `.ts`, `qsTr`) would duplicate ~500 messages and let two locale rules diverge. Bridge: a `Tr` QML singleton with `Q_INVOKABLE t(id)` and `t(id, args)`, plus a `revision` property bumped on locale change; QML writes `text: Tr.t("id", Tr.revision)` (the second argument is ignored and exists only so the binding re-evaluates). The xtask rule "every `tr("...")` id exists in `en`" also greps `Tr.t("...")` in `.qml`. Costs: no Linguist tooling; Qt's own dialog strings follow Qt's `.qm` files, which the bundled build does not ship, so use our own buttons. Rejected: a Fluent-to-`.ts` generator.
- **Config:** `[gui] theme`, `ui_scale`, `language` map to palette, `QGuiApplication` scale settings and `Tr`.

## 5. Accessibility, keys, dialogs, theme following

**Accessibility (SPEC-GUI-031).** Today AccessKit through egui; `tests/gui/a11y.rs` asserts roles, names and values (`Role::Slider`, value text, `get_by_label`).
- Qt Quick items expose role, name and value through the `Accessible` attached property; Qt bridges to AT-SPI on Linux over D-Bus, UIA on Windows, NSAccessibility on macOS ([Qt accessibility overview](https://doc.qt.io/qt-6/accessible.html); the Qt Quick specifics page was not read, **unverified details**). Controls 2 are accessible by default; custom items (waveform, handles) need explicit `Accessible.role/name/value` and actions.
- The waveform needs semantic stand-ins: a slider-like playhead proxy (position, increase/decrease), and one accessible element per loop handle and marker (name, seconds, actions). Keep the expected names in a shared table so both toolkits assert the same names until egui is deleted.
- Tests: replace AccessKit node checks with a `QAccessible` tree walk in a Qt test (`queryAccessibleInterface`, `role()`, `text()`, `value`), which needs no AT-SPI bus. Whether the AT-SPI bridge itself works is checked by hand with Orca/Accerciser (spike S4, exit test). Parity: every control with an a11y assertion today gets an equivalent one.
- Side benefit: the AccessKit AT-SPI advisories (quick-xml, zbus; ADR 0006, M7-11) vanish with eframe.

**Keyboard map.** `control::gui_keys` (646 lines) maps `Key { code, mods }` to `Action`. In Qt, one window-level `KeyFilter` converts `QKeyEvent` (key, modifiers, text, native key for AltGr cases) to `control::Key` and calls `gui_map`. No per-action QML `Shortcut` (it would duplicate the map). Menu items show shortcut text from the control help table. Text fields take focus and bypass the map, as in `keys.rs`. Test: a table of synthetic `QKeyEvent`s against the current `tests/gui/keys.rs` expectations.

**File dialogs and portals.** Replace `rfd` (+ `zbus`) with QML `FileDialog`/`FolderDialog` (QtQuick.Dialogs), which use the platform theme's native dialog; with the `xdgdesktopportal` theme or inside Flatpak that is the XDG portal. In the bundled tarball the portal platform-theme plugin must be bundled and selected (spike S6); fallback is Qt's own dialog. Keep drag-and-drop of files (`DropArea`).

**Theme following.** `QStyleHints::colorScheme` and its change signal (Qt 6.5+, settable from 6.8) follow the desktop's light/dark; accent-colour support depends on the Qt version (**unverified**, spike). Code minimum: Qt 6.5; the bundled build is 6.8.

## 6. Testing

| Today (egui_kittest, lavapipe) | Qt replacement |
|---|---|
| Behaviour tests (`transport`, `values`, `loops_panel`, `trainer*`, `markers`, `slots`, `settings`, `files`, `playlists`, `export_panel`, `stems_panel`, `mix`, `keys`, `mouse`, `waveform`, `stage`, `shell`, `first_run`, `menu`, `panels`) | Three layers. (1) **Presenter tests in plain Rust** (no Qt): state transitions, texts, commands emitted. (2) **QML `TestCase`** (Qt Quick Test: `mouseClick`, `keyClick`, `mouseDrag`) with the real `Engine` on the null audio backend. (3) One Rust integration binary launching the full app (CLAUDE.md layout: `apps/gui-qt/tests/gui_qt/main.rs` with modules). |
| PNG goldens (wgpu) | `QT_QPA_PLATFORM=offscreen` with the software scene-graph backend (`QT_QUICK_BACKEND=software`, `QQuickWindow::grabWindow()`), compared by a small xtask comparer (pixel threshold plus max differing pixels). Pinned test font, locale `en`, dpr 1. Re-recorded once per merged batch (CLAUDE.md). |
| `a11y.rs` | `QAccessible` walk (section 5). |
| `scenario*.rs` | Integration modules above. |

- Headless CI needs no X server and no GPU. Spike S5 must show identical renders on host and vps; if software goldens drift, fall back to structural assertions (geometry, text) and keep screenshots for the README only.
- Parity rule: every test file in `apps/gui/tests/gui` is mapped to a Qt test before egui is deleted; a dropped test is named in the PR with the reason.
- The 60 fps check is a measure binary (like ADR 0004's `measure.rs`) run by hand and in the spike, not a CI gate.
- The 10 to 15 min check budget is at risk from C++, moc and Qt headers; S1 measures it.

## 7. Packaging and build

**Flake** (owner approval for the change): dev shell gets `qt6.qtbase`, `qt6.qtdeclarative` (also `qmllint`), `qt6.qtwayland`, `qt6.qtsvg`, `qt6.qttools`, `kdePackages.qqc2-desktop-style`, `kdePackages.breeze`, `qt6.wrapQtAppsHook` for the package, and env (`QMAKE`, `QT_PLUGIN_PATH`, `QML2_IMPORT_PATH`). nixpkgs unstable has `qt6.qtbase` 6.12.1 (read 2026-12-18). Qt 6.8 is an LTS supported to 2029-10-08 (latest listed 6.8.8), but patch releases beyond the first are commercial-only for open-source users; 6.11 is supported to 2027-03-17 ([Qt Releases](https://doc.qt.io/qt-6/qt-releases.html)). So code to a 6.5 minimum, test on nixpkgs' newest, and bundle the newest 6.8.x that aqtinstall offers.

**CI.** The Linux job gets Qt from the flake as now. The release job (ubuntu-22.04, no Nix, ADR 0009 amendment) needs Qt from outside apt: Ubuntu 22.04 apt has Qt 6.2.x and Debian 12 has 6.4.x (from memory of the distro package lists, **unverified today**), both below our 6.5 minimum.

| Option | Native theming | Reach | Size and cost |
|---|---|---|---|
| **A. Bundle Qt from aqtinstall** (official open-source binaries from download.qt.io; aqtinstall is a pinned Python dev tool) copied into `lib/`, `plugins/`, `qml/` with a launcher script | No (system style plugins cannot load into our Qt). Fusion + palette + bundled `qqc2-breeze-style`. | Official Linux Qt binaries probably target a glibc compatible with 2.35 (**unverified**; S6 tests in `debian:12`). Host needs xcb/wayland client libraries (listed in README). | Estimated 100 to 150 MB unpacked (ICU alone ~30 MB), 40 to 60 MB compressed; **measure**. A third-party download in the release job: pin version and sha256. |
| A2. Bundle a **self-built minimal Qt** (`-no-icu`, only needed modules) | same as A | We control the baseline (build on 22.04) | ~35 to 50 MB compressed; CI Qt build 30 to 60 min cached; our maintenance. Only if A fails. |
| B. **Require system Qt 6** | Yes | Excludes Ubuntu 22.04 and Debian 12 (the ADR 0009 portability test). | Smallest; breaks the portability goal. |
| C. **Raise the baseline** (ubuntu-24.04, Debian 13) | Partly | Ubuntu 24.04 apt Qt is 6.4.x (**unverified**), still below 6.5; drops glibc 2.35 users. | No benefit. Rejected. |

**Recommendation: A for the tarball.** The CLI stays static and Qt-free; the GUI carries its Qt, started through a wrapper that sets `QT_PLUGIN_PATH` and `QML2_IMPORT_PATH`; the `ldd` smoke test covers the Qt libraries. Native theming comes from **Flatpak (M8+, `org.kde.Platform` runtime, which ships Qt and KDE Frameworks incl. `qqc2-desktop-style`; check the runtime version then)**, distro packages (system Qt 6.5+) and the Nix package. The README states the difference. If the owner needs native theming in the tarball, B is the only path and costs old-distro support (O1).

Other notes: `cargo xtask dist` builds the GUI behind a feature or separate member so CLI builds and `cargo deny` stay fast; Qt libraries go into the SBOM by hand (cargo-cyclonedx does not see them) and into the `docs/legal` notices (LGPL text, source offer); at the switch the `epaint_default_fonts` exception in `deny.toml` and the bundled fonts disappear (system fonts are used).

## 8. Migration strategy

Order (recommended): **spike, ADR, `apps/gui-qt` beside `apps/gui`, parity, switch the `lento-gui` binary, delete egui in a separate PR.** Rejected: in-place rewrite (the app is broken for weeks, and the collision rule forbids parallel edits of `app.rs`) and embedding egui in Qt (two event loops, no a11y).

- The Qt app builds as `lento-gui-qt` in a Qt CI job only; `lento-gui` (egui) stays the shipped GUI until the switch.
- New GUI features go to Qt only: **M7-10** (stem strip; `mixer::rows` is toolkit-free; a QML `Repeater`), **M7-08** (key display: add the text builder to `control` first, then one header label), **M7-13** (screenshots after the switch, from the offscreen render or a real window). To keep egui releasable, it gets only a minimal key label (a few lines) and no strip. If Qt is not at parity by the M7 freeze, `v1.1.0` ships the egui GUI without the strip and Qt follows (O5; D7 leaves 1.1.0 vs 2.0.0 open, and a toolkit change could justify 2.0.0).
- M7-11 (eframe/accesskit upgrade) is dropped if the switch lands first.
- At the switch: remove `eframe`, `egui`, `rfd`, `egui_kittest`, AccessKit and the font exception; update `CLAUDE.md` (stack, commands), `docs/dev/architecture.md`, `PLAN.md`, `docs/api` packs; ADR 0012 supersedes 0004 and amends 0006 (GUI crates) and 0009 (tarball).

**Parity checklist** (a row is done when the Qt test for it exists):

| Egui module(s) | Qt component | Spec |
|---|---|---|
| `app.rs`, `menu.rs`, `sidebar.rs`, `drawer.rs` | Main window, menu bar, side panels, drawer | GUI-001, 014 |
| `waveform.rs` | `WaveformItem`, overview, zoom/pan, handles | GUI-002, 010 |
| `transport.rs`, `value.rs`, `trainer.rs`, `trainer_panel.rs` | Transport, value controls, trainer | GUI-011 |
| `files.rs`, `playlists.rs`, `first_run.rs`, `dialog.rs` | Open, recent, playlists, first run, dialogs | GUI-012 |
| `loops_panel.rs`, `slots.rs`, `writable.rs` | Markers, named loops, slots, rename | GUI-013 |
| `mix_panel.rs`, `stems_panel.rs`, `export_panel.rs`, `export_settings.rs` | EQ/mix, stems, export | GUI-014 |
| `settings.rs`, `theme.rs`, `i18n.rs`, `errtext.rs` | Settings, themes, language, error texts | GUI-015, 030, 031 |
| `keys.rs` + `control::gui_keys` | Key filter | GUI-020 |
| `stage.rs` | Stage mode | GUI-003 |
| `extras.rs` | review during Q11 | - |
| `tests/gui/a11y.rs` | `QAccessible` tests | GUI-031 |

## 9. Work breakdown

Tiers per CLAUDE.md. Size in agent-sessions (about one 400-line PR with review). `flake.nix`, workspace `Cargo.toml`, CI and `deny.toml` are one issue at a time (Q1 and Q17 own them).

**Wave 0 (owner steps).** ADR 0012 "GUI in Qt 6" (drafted from this plan and the spike result). **Dependency approvals:** `cxx-qt`, `cxx-qt-build`, `cxx-qt-lib` and their `cxx`-family dependencies (MIT/Apache), the Qt system libraries, `aqtinstall` as a CI dev tool; later removal of the egui crates.

**S0 Spike (Opus, 2 sessions, in `spikes/qt-spike/`, outside the workspace).** Pass/fail:
1. S1 cxx-qt builds in `nix develop` with Cargo alone; extra clean-build time ≤ 3 min on the vps.
2. S2 QML window with a Rust QObject (property, signal, invokable) and a worker thread posting back via `CxxQtThread`: no deadlock, ≤ 20 lines of hand-written `unsafe`.
3. S3 `WaveformItem` with a real 10-minute pyramid, ADR 0004's 8 s zoom run: bar in section 3, Wayland and X11, dpr 1 and 1.5.
4. S4 a custom item with `Accessible` properties seen in Accerciser/Orca (manual, GNOME and KDE) and in a `QAccessible` test.
5. S5 offscreen software screenshot identical (or ≤ 0.01 % pixels differ) on host and vps, twice.
6. S6 aqtinstall Qt 6.8.x bundle built on ubuntu-22.04 runs in `debian:12` under X11 and Wayland; portal dialog opens; report size.
7. S7 `org.kde.desktop` loads on system-Qt KDE; Fusion + palette follows dark mode on GNOME; `qqc2-breeze-style` is bundlable.

Overall: S1 to S5 must pass; S6/S7 may fall back to A2/Fusion. A failing S2 or S3 means the C-ABI variant or cancelling; report to the owner after 2 sessions.

| # | Issue | Tier | Deps | Size |
|---|---|---|---|---|
| Q1 | `apps/gui-qt` scaffold: member, `cxx-qt-build`, flake Qt packages, xtask/CI Qt job, empty QML window | Opus (FFI, build) | W0, S0 | 1.5 |
| Q2 | Engine bridge: `PlayerModel`, `FrameTick`, event drain, `worker`, `CxxQtThread` hand-back | Opus (threading) | Q1 | 2 |
| Q3 | `WaveformItem` (C++ QSG), `WaveModel`, `updatePolish` columns, playhead/loop overlay | Opus | Q2 | 2 |
| Q4 | Waveform input: loop drag, handles, wheel, markers, overview, tests | Sonnet (+ Opus review) | Q3 | 1.5 |
| Q5 | `Tr` singleton + xtask `.qml` id grep; `LentoStyle`, palette, colour scheme, scale, style choice | Sonnet | Q1 | 1.5 |
| Q6 | Key filter, `gui_map` tests, help screen | Sonnet | Q2 | 1 |
| Q7 | Shell: main window, menu, panels, transport, value controls | Sonnet | Q2, Q5 | 2 |
| Q8 | Loops, markers, slots, drawer, rename | Sonnet | Q4, Q7 | 1.5 |
| Q9 | Trainer, EQ/mix panels | Sonnet | Q7 | 1.5 |
| Q10 | Stems panel + M7-10 strip + M7-08 key label | Sonnet | Q7 | 2 |
| Q11 | Export panel, settings, errtext, first run, extras | Sonnet | Q7 | 2 |
| Q12 | Files, recent, playlists, dialogs, portal dialogs, drop | Sonnet | Q7 | 1.5 |
| Q13 | Stage mode | Haiku | Q7 | 0.5 |
| Q14 | Test infra: presenter harness, QML TestCase runner, snapshot comparer | Sonnet | Q1 | 1.5 |
| Q15 | Port remaining behaviour tests per the section 8 map | Haiku/Sonnet | Q8 to Q13 | 3 |
| Q16 | Accessibility pass, waveform proxies, `QAccessible` tests, Orca checklist | Sonnet (+ Opus review) | Q8 to Q12 | 2 |
| Q17 | Release: aqtinstall bundle in `xtask dist`, launcher, `debian:12` smoke test, notices, SBOM | Opus (packaging) | Q1, S6 | 2 |
| Q18 | Parity audit, switch binary, delete egui, docs and `CLAUDE.md` | Sonnet + owner | all | 2 |
| Q19 | Flatpak on the KDE runtime, M7-13 screenshots | Sonnet | Q18 | 1.5 |

Waves: **W1** Q1, then Q2, Q5, Q14 in parallel. **W2** Q3 (Opus), Q6, Q7. **W3** Q4, Q8 to Q13 (at most 4 Sonnets at once, disjoint files). **W4** Q15, Q16, Q17, then Q18, Q19. About 37 sessions with S0 (about 5 Opus, 30 Sonnet/Haiku), plus reviews of Opus issues.

## 10. Risks, effort, owner decisions

**Risks.**
1. cxx-qt API churn and gaps (no confirmed `QSGNode` wrapper): C++ for the item, pinned version, C-ABI fallback.
2. Build time: C++, moc and Qt headers may break the 10 to 15 min budget (S1; heavy runs on the vps).
3. Native theming on GNOME and in the tarball is weaker than the goal's wording (sections 2, 7).
4. Bundled Qt size and host libraries (xcb, wayland) on old distros (S6).
5. Deterministic software snapshots (S5); else fewer pixel goldens.
6. Accessibility parity: the Qt AT-SPI path differs from AccessKit; custom items need hand work; manual Orca testing needed.
7. Qt LTS patch policy: we bundle a fixed version and must track security fixes ourselves.
8. Mobile licensing: an iOS Qt app probably needs a commercial Qt licence (unverified).
9. M7-08/10/13 wait on the rewrite (fallback in section 8).
10. QML typos are runtime errors: run `qmllint` in `xtask check`.

**Effort.** About 5 to 6k lines QML, 3 to 4k lines Rust glue and presenters, ~0.5k lines C++, ~4k lines tests. With 4 Sonnet + 1 Opus: 6 to 9 weeks wall clock to parity; about 12 if the spike forces A2 or the C-ABI variant. Polish (focus order, high contrast, HiDPI, Wayland quirks) will dominate the tail, not the first 80 %.

**Decisions for the owner** (recommendation first):
- **O1** "Native" means: system-Qt builds native, tarball follows palette only (recommended); or native required in the tarball (then option B, dropping Debian 12 / Ubuntu 22.04).
- **O2** Binding: cxx-qt + small C++ (recommended); alternative C-ABI shell.
- **O3** Tarball: bundle Qt via aqtinstall, A2 only if needed (recommended).
- **O4** Approve the 2-session spike and the Wave 0 dependency list; ADR 0012 after the spike (recommended).
- **O5** If Qt misses parity at the M7 freeze: ship `v1.1.0` with egui and Qt later (recommended), or hold the release.
- **O6** Drop `rfd` and the font exception at the switch; system fonts (recommended).
- **O7** Legal read on Qt LGPL and iOS before M8; budget a commercial Qt licence if the mobile app uses Qt (not blocking now).
- **O8** Keep Fluent for text, not Qt Linguist (recommended).
- **O9** Approve a Qt CI job and `qmllint` in `xtask check` (CI change: owner).

Sources read 2026-12-18: [cxx-qt](https://github.com/KDAB/cxx-qt), [cxx-qt on crates.io](https://crates.io/api/v1/crates/cxx-qt), [qmetaobject-rs](https://github.com/woboq/qmetaobject-rs), [Qt Quick scene graph](https://doc.qt.io/qt-6/qtquick-visualcanvas-scenegraph.html), [Qt accessibility overview](https://doc.qt.io/qt-6/accessible.html), [Qt Quick Controls changes in Qt 6](https://doc.qt.io/qt-6.9/qtquickcontrols-changes-qt6.html), [qqc2-desktop-style](https://github.com/KDE/qqc2-desktop-style), [qqc2-breeze-style](https://github.com/KDE/qqc2-breeze-style), [Qt releases](https://doc.qt.io/qt-6/qt-releases.html), [Arch wiki: consistent look](https://wiki.archlinux.org/title/Consistent_look), nixpkgs `qt6.qtbase` (NixOS MCP search).
