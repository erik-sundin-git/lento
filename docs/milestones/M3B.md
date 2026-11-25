# M3B: GUI fixes after release 0.1

## Handoff (read first; keep this section current)

_Created 2026-11-16 from the owner's first hands-on notes on the M3 GUI. **Starts after M3** (after the `v0.1.0` tag). Nothing started yet. Process, helper scripts and GUI facts: as in `docs/milestones/M3.md` "Handoff" (vps checks, snapshots on the vps, one review pass for Sonnet issues)._

## Goal and exit criteria

**Goal:** fix the problems the owner found when trying the 0.1 GUI.

**Exit criteria:**
- Every issue below is merged, each with a regression test (kittest where it is GUI behaviour), and `cargo xtask check` passes on main.
- The owner re-tries the four reported problems in `slowdown-gui` and confirms them fixed.

## Issues

### M3B-01 Deleting saved loops is not discoverable (Sonnet; one review)
- Owner: "no way to delete saved loops."
- Today delete exists only in the right-click menu of a slot button (`apps/gui/src/slots.rs`, M3-15), and through no key in the GUI. First confirm whether the context menu works at all on a real window; if it does, the problem is discoverability.
- Fix: a visible way to delete the active saved loop (e.g. a small `×` on the active slot, or a delete entry next to the save button), plus a GUI key for it (the TUI uses `X`; check `control::gui_bindings` for clashes). No confirmation dialog (design note "Fast and minimal"); consider an undo message instead.
- Tests: kittest delete through the visible control and through the key; the session autosaves the deletion.

### M3B-02 More than 9 saved loops (Sonnet; one review; same agent as 01)
- Owner: "what happens when you have more than 9 loops?"
- Today loops beyond slot 9 have no button; a message says so (M3 backlog, M3-15). They can be reached only by prev/next.
- Fix: the header shows slots 1–9 and a `+N` / "More…" button that opens a compact list of all saved loops (recall, rename, delete). `1`–`9` keys stay as they are.
- Tests: kittest with 12 loops: the overflow list shows all 12 and recalling loop 11 sets the loop.

### M3B-03 Open file does not work (Sonnet; one review)
- Owner: "open file doesn't work" (Ctrl+O / the Open button).
- `Files::open_dialog` (`apps/gui/src/files.rs`) runs `rfd::FileDialog::pick_file()` (feature `xdg-portal`) on a thread and silently does nothing when it returns `None`, so a portal error looks like a cancel.
- The owner's machine: sway, `xdg-desktop-portal` active, `/etc/xdg/xdg-desktop-portal/sway-portals.conf` has `default=gtk`, `gtk.portal` installed. So the portal looks configured; find the real cause first (run the GUI from `nix develop` and outside it; check the D-Bus call, `journalctl --user -u xdg-desktop-portal`, and whether `Msg::Picked` is handled).
- Fix: the actual cause, plus: a portal failure shows a message in the status line instead of nothing (use `rfd::AsyncFileDialog` or `ashpd` directly if rfd hides the error); and a fallback when no FileChooser portal exists (a typed path field, or `zenity`/`kdialog` if present — no new crates without an ADR).
- Tests: a unit test that a dialog error becomes a status message; a manual check by the owner on sway.

### M3B-04 Dragging in the trainer popover also drags the loop (Sonnet; one review)
- Owner: "when dragging to change a value in the trainer menu it drags the loop as well."
- Likely cause: the waveform reads raw pointer input (`apps/gui/src/waveform.rs`) without checking that the pointer is over its own layer, so a drag in a popover or window above it also reaches it. The marker and slot menus, the rename prompts and the settings window may have the same problem.
- Fix: the waveform ignores presses that start over another layer (`ctx.layer_id_at(pos)` / `is_pointer_over_area`, or use its `Response` instead of raw input).
- Tests: kittest: a drag on a trainer popover value changes the value and leaves `view.region` unchanged; the same for the settings window over the waveform.

### M3B-06 `slowdown-gui --version` (Sonnet; with 03)
- The GUI reads its first argument as a file, so `--version` tries to open a file. Add `--version`/`--help` handling (no clap needed for two flags, or clap if the GUI already pulls it).

### M3B-05 `audio-out` timing test flaky on a loaded vps (Sonnet; test-only, orchestrator checks)
- Added by the orchestrator: `null::tests::system_clock_smoke` failed twice in full checks while the vps load was 12–15 (passes on rerun). Make its tolerance hold under load (assert progress and an upper bound, not a tight rate), then 20 runs under load on the vps.

## Waves

```
Wave 1  01+02 saved loops (one agent)   03 open file   04 popover drag   05 flaky test (orchestrator)
```

## Progress

| Issue | Model | Status |
|---|---|---|
| M3B-01 | Sonnet | – |
| M3B-02 | Sonnet | – |
| M3B-03 | Sonnet | merged 2026-11-25 (`56b0884`); cause: rfd dlopens `libdbus-1.so`, missing from the flake runtime libs; owner confirmed on sway |
| M3B-04 | Sonnet | – |
| M3B-05 | orchestrator | – |
| M3B-06 | Sonnet | – |
