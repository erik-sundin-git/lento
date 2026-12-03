<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# M4 exit test: the owner's findings

The owner's notes from the exit test (started 2026-12-03), as change requests. Steps: the manual
checklist at the end of `M4-ac-audit.md` and stories S9–S17, S19. The leader turns this list into
issues after the test; nothing here is fixed yet unless its status says so.

| # | Area | Change | Status |
|---|---|---|---|
| 1 | Playlist sidebar | Rename **Add…** to **Add song…** (clearer). | open |
| 2 | Playlist sidebar | Rename **Import…** to **Open playlist…** (it loads an `.m3u`/`.m3u8` as the current list). | open (proposed) |
| 3 | Playlist sidebar | File filters in the pickers: audio files for Add song, `.m3u`/`.m3u8` for Open playlist. | open (proposed) |
| 4 | Playlist sidebar | Add song takes several files at once (multi-select). | open (proposed) |
| 5 | EQ presets (bug) | Clicking an EQ preset also clicks the timeline and moves the playhead (the click goes through to the waveform). | open |

## Notes
- Running the GUI: `nix develop -c target/release/lento-gui FILE` or `nix run .#lento-gui -- FILE`
  (outside the dev shell the binary cannot find the Wayland library on NixOS).
