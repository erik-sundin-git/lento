<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# M4 exit test: the owner's findings

The owner's notes from the exit test (started 2026-12-03), as change requests. Steps: the manual
checklist at the end of `M4-ac-audit.md` and stories S9–S17, S19. The leader turns this list into
issues after the test; nothing here is fixed yet unless its status says so.

| # | Area | Change | Status |
|---|---|---|---|
| 1 | Playlist sidebar | Rename **Add…** to **Add song…** (clearer). | fixed (M4-28) |
| 2 | Playlist sidebar | Rename **Import…** to **Open playlist…** (it loads an `.m3u`/`.m3u8` as the current list). | fixed (M4-28) |
| 3 | Playlist sidebar | File filters in the pickers: audio files for Add song, `.m3u`/`.m3u8` for Open playlist. | fixed (M4-28) |
| 4 | Playlist sidebar | Add song takes several files at once (multi-select). | fixed (M4-28) |
| 5 | EQ presets (bug) | Clicking an EQ preset also clicks the timeline and moves the playhead (the click goes through to the waveform). Cause: `apps/gui/src/waveform.rs` `detail_input` (and the overview at ~l.377) read the raw pointer press and only check `rect.contains`, not whether a popup or another layer is on top. Fix: also require the press layer to be the waveform's (`ctx.layer_id_at(origin) == Some(ui.layer_id())`) or use the widget's response. | fixed (M4-29) |
| 6 | Pitch (owner decision) | **Formant preservation on by default.** Change the spec (SPEC-PLAY-030 AC6 in `docs/spec/playback.md`: "off by default" → on; owner approved 2026-12-03), the session default (`crates/session/src/model.rs` `formant: false`), and check the live CPU budget (`cargo xtask bench-check`, live CPU ≤ 25 %) with formants on. Existing sessions keep their stored value. | fixed (M4-30; live CPU with formants on: 10.4 % best, 5.4 % fast, budget 25 %) |
| 7 | View (owner) | **Hide the trainer strip:** a key (proposed **Ctrl+T**, free; plain `T` starts/stops the trainer) and a View menu entry "Trainer strip" next to "Library sidebar" and "Drawer" (`crates/control/src/menu.rs` View menu, `gui_keys.rs` like `ToggleDrawer`, a new `UiAction::ToggleTrainerStrip`; the strip is drawn in `apps/gui/src/app.rs` ~l.434). Saved with the shell layout like the sidebar and drawer. | fixed (M4-30; Ctrl+T, View > Trainer strip, `[gui] trainer_strip`) |

## Result (owner, 2026-12-03)
Exit test done. Fix all 7 items above, then tag `v0.2.0`. Some manual checklist items were not run
(they do not block the tag). The trainer chime (silent, no engine cue command) moves to M5.

## Notes
- Running the GUI: `nix develop -c target/release/lento-gui FILE` or `nix run .#lento-gui -- FILE`
  (outside the dev shell the binary cannot find the Wayland library on NixOS).
