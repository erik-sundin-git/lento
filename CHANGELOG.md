# Changelog

## Unreleased
- The GUI is now Qt 6 / QML (`lento-gui`, ADR 0012). The egui GUI is removed, with its font
  notices. The `lento-gui` release tarball bundles Qt; the plain `lento` tarball holds only the
  terminal program. `nix run .#lento-gui` starts the Qt GUI.
- Drag a song from Recent files onto the playlist section to add it to the open playlist.
- `theme = "system"` takes its colours from qt6ct (Stylix, for example) when `QT_QPA_PLATFORMTHEME`
  is set.

## 1.0.0-rc3 (2026-12-21)
Fixes from testing rc2.

- The library sidebar keeps the width it is dragged to (it snapped back on release).
- A song added to the playlist from Recent files shows its title, not only the file name.
- Moving or resizing a loop (flags, Shift+drag, nudges, typed A/B, halve/double, undo) keeps
  looping on or off as it was; only a new loop switches looping on.

## 1.0.0-rc2 (2026-12-21)
Fixes from testing rc1.

- The library sidebar and the side drawer can be resized by dragging their inner edge; the
  widths are kept (`gui.sidebar_width`, `gui.drawer_width`).
- Right-click on a recent file: "Add to playlist" (adds it to the open playlist).
- The empty "Folders" section is gone from the sidebar (folders come after 1.0).
- A loop that is switched off is drawn grey; double-click inside the loop switches it on or off.
- The A and B flags can be dragged by their letter tab as well as their line.

## 1.0.0-rc1 (2026-12-18, M6)
First release candidate for 1.0: packaging, accessibility, translations and documentation.

- Release: a Linux x86_64 tarball on GitHub (`lento`, `lento-gui`, man pages, licences,
  Rubber Band linked statically; runs on glibc 2.35 or newer with ALSA or PulseAudio, no
  PipeWire library needed), a source tarball, `SHA256SUMS` and a CycloneDX SBOM, built by a release
  workflow on tags; the Nix flake (`nix run github:erik-sundin-git/lento`). Flatpak, Flathub
  and AUR come later.
- Frozen for 1.x: the CLI flags (inventory test) and the session file format v1 (unknown
  fields are kept).
- Accessibility: screen-reader roles, names and values for the waveform, playhead, loop
  handles and mixer faders (AccessKit).
- Translations: every GUI, terminal-player and CLI message goes through Fluent; English and
  Swedish (`gui.language`, else the system locale).
- A three-step first-run hint (drag to loop, set A/B while playing, try the trainer); "Don't
  show again" sets `gui.first_run_hint = false`.
- Export and loop packs ask where to save when the song's folder is not writable; a batch
  into a read-only folder reports it once.
- Docs: a user guide in `docs/user/`, man pages (`man lento`), architecture notes,
  CONTRIBUTING with the CLA.

## 0.3.0 (2026-12-13, M5)
Stems: split a song into named stems and mix them before the time-stretcher.

- `lento-stems`: built-in HTDemucs splitter over ONNX Runtime (`htdemucs`, optional
  `htdemucs_ft`), any input sample rate; external `demucs` / `audio-separator` backends.
  Models are never downloaded on their own: `lento stems download` with a SHA-256 manifest.
  Stems are cached as FLAC; nothing assumes four stems.
- Stem mixer: per-stem gain, mute and solo, ramped without clicks, summed before the one
  stretcher, so stems stay in time at any speed and in loops. Mixes and presets (no bass, bass
  only, no drums, drums + bass) are saved per song.
- CLI: `lento stems split|list|models|download`, `lento render --stems "bass=off,vocals=-6dB"`,
  and the `f` mixer in `lento play`. GUI: Stems tab with download, split, cancel and a mixer
  strip; export uses the current mix.
- Trainer chime checked end to end. `.stem.mp4` import/export is deferred.

## 0.2.0 (2026-12-05, M4)
Feature parity for practice use.

- 10-band EQ with presets, channel modes (mono, left/right, centre cut), balance and volume.
- Export to WAV, FLAC, Ogg Vorbis, Opus and MP3 (`--features mp3`), with loudness option;
  export runs the same DSP chain as live playback. Batch export of a folder from the CLI.
- Loops and markers drawer, trainer panel with a chime at the target speed, stage mode,
  playlists, menus, video soundtracks (MOV/M4V/MKV/WebM).
- Formant preservation is on by default.

## 0.1.0
First release: core engine, command-line tool and a minimal GUI.

- Engine (M1): decoding of MP3, AAC/M4A, FLAC, Ogg Vorbis, WAV and AIFF with encoder-delay
  removal; Rubber Band time-stretch (speed 20-400% without changing pitch) and pitch shift;
  `lento render` writes the processed audio to a file.
- Practice features (M2): live playback with A-B loops (crossfaded in the source reader),
  markers, saved named loops, the speed trainer, per-song session restore, and a terminal
  player (`lento play`) with waveform overview.
- GUI (M3): `lento-gui` with a zoomable waveform, transport, speed and pitch controls,
  drag-to-loop, saved loops and trainer, keyboard shortcuts, drag-and-drop, settings window,
  dark/light/high-contrast themes and a playhead offset for latency compensation.
- Packaging: CLI/GUI tarball, Corresponding Source tarball (with vendored crates) and a Nix flake
  package (`nix build`, `nix run`). App id and name are placeholders until the M6 rename.
- Deferred past 0.1: the playhead-offset test click and the B/E bypass keys.
