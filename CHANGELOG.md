# Changelog

## 0.1.0
First release: core engine, command-line tool and a minimal GUI.

- Engine (M1): decoding of MP3, AAC/M4A, FLAC, Ogg Vorbis, WAV and AIFF with encoder-delay
  removal; Rubber Band time-stretch (speed 20-400% without changing pitch) and pitch shift;
  `slowdown render` writes the processed audio to a file.
- Practice features (M2): live playback with A-B loops (crossfaded in the source reader),
  markers, saved named loops, the speed trainer, per-song session restore, and a terminal
  player (`slowdown play`) with waveform overview.
- GUI (M3): `slowdown-gui` with a zoomable waveform, transport, speed and pitch controls,
  drag-to-loop, saved loops and trainer, keyboard shortcuts, drag-and-drop, settings window,
  dark/light/high-contrast themes and a playhead offset for latency compensation.
- Packaging: CLI/GUI tarball, Corresponding Source tarball (with vendored crates) and a Nix flake
  package (`nix build`, `nix run`). App id and name are placeholders until the M6 rename.
- Deferred past 0.1: the playhead-offset test click and the B/E bypass keys.
