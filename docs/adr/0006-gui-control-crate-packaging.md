# ADR 0006: GUI app, shared control crate and 0.1 packaging

- Status: accepted (owner approved items 1–7 of `docs/milestones/M3.md` on 2026-11-14, and the font-licence exception the same day)
- Date: 2026-11-14
- Amended by ADR 0012: the egui/eframe/egui_kittest crates, the font exception and `rfd` were removed 2026-12-22 (M7 Q18); the `control` crate part stands.

## Context
M3 builds the desktop app (`lento-gui`) and ships release 0.1 (PLAN.md M3). ADR 0004 chose
egui/eframe with a wgpu waveform, but the crates were never added. M3 also needs:
- a native file dialog through the XDG portal (SPEC-GUI-012);
- one set of action rules for the GUI and the terminal player (SPEC-INPUT-001, SPEC-LOOP-001 AC2);
- a config writer for the Settings dialog that keeps the user's comments and unknown keys;
- Flatpak tooling for the 0.1 test bundle.

## Decision
- **GUI crates** (in `apps/gui`):
  - `eframe` 0.37 (no default features; `wgpu`, `wayland`, `x11`, `default_fonts`, `accesskit`) and `egui` 0.37. MIT OR Apache-2.0.
  - `rfd` 0.18 with only `xdg-portal` (MIT). It brings `zbus` (MIT). We use it rather than calling `ashpd` directly: one small API for open dialogs on Linux now and macOS/Windows later.
  - `egui_kittest` 0.37 with `wgpu` + `snapshot`, dev-dependency only (MIT OR Apache-2.0). Snapshots render on lavapipe in CI.
- **Config writer:** `toml_edit` 0.25 in `crates/config` (MIT OR Apache-2.0). Settings edits the file in place, so comments and unknown keys stay.
- **Minimum Rust version: 1.85 → 1.95.** egui, eframe and egui_kittest 0.37 require 1.95. The flake ships 1.99. This doesn't force the ratatui 0.30 move noted in ADR 0005.
- **Font licences.** `epaint_default_fonts` (egui's bundled Ubuntu-Light, Hack and emoji fonts) is `(MIT OR Apache-2.0) AND OFL-1.1 AND Ubuntu-font-1.0`. `deny.toml` allows OFL-1.1 and Ubuntu-font-1.0 **for this crate only** (`[[licenses.exceptions]]`). The global allow list is unchanged. The fonts are data shipped next to a GPL program, as Debian and Fedora do. The release tarball and the Flatpak carry their licence texts (M3-13).
- **New internal crate `crates/control`.** It is toolkit-free: `Action`, `View`, the planner, the loop-key rules, `Key` with the TUI and GUI maps, the help table, `WaveSource`, `Viewport`, `PlayheadEstimator`, and session ↔ engine restore and autosave. Frontends may depend on it (CLAUDE.md layout updated). It has no third-party dependencies of its own. It may start the pyramid fill thread, and it never runs on an audio thread.
- **Engine API additions** (M3-05): `Engine::song_pcm() -> Option<Pcm>`, and re-exports of `Pcm` and `PeakPyramid`. `PlayerSnapshot::position_stamp_ns` is added only if M3-07 measures frame-to-frame jitter above 1 ms.
- **Config API additions:** `[gui]` `theme`, `ui_scale`, `playhead_offset_ms`; `[practice]` `crossfade_ms`, `nudge_ms`, `pre_roll`, `count_in`.
- **Tooling in `flake.nix`:** `flatpak`, `flatpak-builder`, `appstream` (`appstreamcli`), `desktop-file-utils`, and Python with `aiohttp` + `tomlkit` for `flatpak-cargo-generator.py`. The generator itself is pinned in `packaging/flatpak/` (M3-13). The Flathub remote, `org.freedesktop.Platform`/`Sdk` 24.08 and the `rust-stable` extension are installed per user on the building machine. Rubber Band is built as a Flatpak module from its release tarball with a pinned hash.
- **CI:** the linux job runs kittest on lavapipe (`VK_DRIVER_FILES=$LAVAPIPE_ICD`). A Flatpak job runs on changes to `packaging/` or `Cargo.lock`.
- **Release 0.1:**
  - `dist/` holds the CLI tarball, a GPL source tarball (`cargo vendor`) and `lento-0.1.0.flatpak`. Nothing is uploaded, because there is no remote yet.
  - The CLI binary is a Nix build with its interpreter set back to the system `ld-linux`. Its glibc floor is nixpkgs glibc, so only recent distros are supported. Broader portability waits for M7 (was M6; milestones renumbered 2026-11-16).
  - The Flatpak app id is `io.github.lento.Lento` (renamed from the `slowdown` placeholder in M4-R; final check at M7).
  - The `v0.1.0` tag waits for the owner's exit test.

## Consequences
- The lock file grows by about 300 crates (wgpu, winit, AccessKit, zbus). Clean GUI builds are slow; heavy runs go to the vps.
- `cargo deny check advisories` is not part of `xtask check`. As of 2026-11-14 it reports these on the new tree:
  - RUSTSEC-2026-0194/0195: `quick-xml` 0.38 through `zbus_xml`, used by AccessKit's AT-SPI bridge. It parses D-Bus introspection XML from the session bus, so the risk is low. Upstream must move to a fixed `quick-xml`.
  - unmaintained notices for `zbus_names`, `zvariant` and `zvariant_derive`, plus the existing `paste` notice through ratatui.

  We recheck these at the 0.1 release.
- The GUI and the terminal player cannot drift apart on loop and key rules, because both call `control::plan`.

## Evidence
- `cargo deny --offline check licenses bans sources` passes with the crate-scoped exception. Without it, the only rejection is `epaint_default_fonts`.
- MSRVs: eframe/egui/egui_kittest 0.37 need 1.95, wgpu 30 needs 1.87, toml_edit 0.25 needs 1.85.
- The spike `spikes/egui-waveform` (ADR 0004) built and ran with the same eframe features.
