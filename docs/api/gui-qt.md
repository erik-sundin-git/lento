<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# `lento-gui-qt` context pack

Qt 6 / QML desktop GUI (ADR 0012), beside the egui `apps/gui` until the switch.

## Summary
Binary `lento-gui-qt` (Q1 scaffold): a QML `ApplicationWindow` titled "Lento" plus a Rust QObject bridge built with cxx-qt (pinned `=0.10.0`). No library API; no workspace dependencies yet (the view layer over `lento-control` comes next).
- Layout: `src/main.rs` (app start), `src/bridge.rs` (`#[cxx_qt::bridge]` QObjects), `qml/*.qml` (QML module `org.lento.app`, compiled into the binary; root `qrc:/qt/qml/org/lento/app/qml/Main.qml`), `cpp/` (hand-written C++; the only exported include root, headers included as `lento-gui-qt/<name>.h`), `build.rs` (register every new `.rs` bridge and `.qml` file there).
- `AppBridge` (QML element): one property `status: QString`; proves QML reads and writes Rust-owned state.
- Q5: `Tr` QML singleton (`qml/Tr.qml` over Rust `TrBackend`; `Tr.t(id)`, `Tr.t(id, {k: v})`, `Tr.setLanguage(code)`; bindings re-evaluate through `revision`; language from `[gui] language`/locale env; ids must exist in en and sv, checked by `cargo xtask check` qml-id step). `LentoStyle` singleton (`theme`, `uiScale` from `[gui] theme`/`ui_scale`; sizes, focus ring, palette, waveform colours; `system` follows `QStyleHints::colorScheme`). Deps: `lento-control`, `lento-config`.
- Style: `QT_QUICK_CONTROLS_STYLE` wins; else `[gui] style`; else `org.kde.desktop` if its qmldir is found (`style::qml_import_dirs`), else Fusion (`style::choose_style`). Exit code 2 when the QML root fails to load (`objectCreationFailed`).
- Arguments: `--smoke` (load, round-trip `status`, render 3 frames, exit 0; 3 = mismatch, 4 = no frames in 20 s), `--qml <url>` (another root; tests).
- Rules (ADR 0012): `#[cxx_name = "camelCase"]` on every QML-visible name (cxx-qt 0.10 does not camel-case); per-frame work from a `FrameAnimation`; never the crate dir as `crate_include_root` (no-op rebuild goes from ~0.1 s to ~10 s); Qt only in this crate.
- Build: needs the dev shell's Qt (`QMAKE` = `qt6.env` qmake, no KDE style packages). Not in `default-members`: plain `cargo build` skips it; `cargo build -p lento-gui-qt` builds it. Cold, cxx-qt-lib's ~264 C++ units take minutes; sccache (`RUSTC_WRAPPER`) caches them.
- Checks: `cargo xtask check` runs it as a separate step (clippy, `qmllint` over `qml/**`, tests); `--part qt` runs only that (CI job `linux (qt)` under Xvfb + lavapipe); `--changed` includes it only when `apps/gui-qt/`, `flake.*` or `Cargo.lock` change.
- Tests (`tests/gui-qt/`): run the binary as a child, platform `offscreen` by default (no window on the desktop) or `LENTO_QT_TEST_PLATFORM` (CI: `xcb`); the harness clears desktop theme variables and applies `LENTO_QT_TEST_FONTCONFIG`/`LENTO_QT_TEST_EGL_VENDOR` from the dev shell. `offscreen` draws no `QSGGeometryNode`, so future waveform snapshots need xcb + lavapipe.
