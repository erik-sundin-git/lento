<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Architecture (work in progress)

Lento is practice software for musicians: time-stretch and pitch shift, A-B loops, markers, speed trainer, EQ, stems and export. A GUI (`lento-gui`) and a CLI (`lento`) share one engine. Rust workspace, Linux first.

## 1. Crates and dependency rules

| Crate / app | Owns |
|---|---|
| `types` | Plain shared values and parsers (`Speed`, `Pitch`, `Time`, loops, markers). No I/O. |
| `decode` | File to gapless f32 `Pcm` (Symphonia), background decode. |
| `dsp` | `Stretcher` trait, Rubber Band adapter, `Chain`, `LoopReader`, `StemMix`, EQ, limiter. No I/O, no threads. |
| `audio-out` | `AudioOutput` trait: cpal and null backends. |
| `analysis` | Waveform peaks and the lock-free peak pyramid. |
| `stems` | Stem separator trait, jobs, FLAC cache, model download, ONNX and external backends. |
| `session` | Per-song JSON session store and song identity. |
| `config` | Layered settings and `config.toml` writer. |
| `engine` | The player: commands in, events out, control, DSP and audio threads. |
| `control` | Toolkit-free actions and view logic shared by GUI and terminal player. |
| `render` | Offline export through the same `dsp::Chain`. |
| `platform` | OS integration placeholder (empty; TODO(verify) plans). |
| `testkit` | Dev-only signals, measurements, alloc checks. |
| `apps/cli`, `apps/gui` | Frontends (`lento`, `lento-gui`). |
| `xtask` | Repo tooling (`check`, `golden-update`, ...). |

Dependency graph (from `cargo metadata --no-deps`, normal deps only):

```mermaid
graph TD
  config --> types
  dsp --> types
  session --> types
  engine --> analysis
  engine --> audio-out
  engine --> decode
  engine --> dsp
  engine --> types
  render --> decode
  render --> dsp
  render --> types
  stems --> decode
  stems --> dsp
  control --> engine
  control --> session
  control --> stems
  control --> types
  cli --> config
  cli --> control
  cli --> engine
  cli --> render
  cli --> session
  cli --> types
  gui --> config
  gui --> control
  gui --> engine
  gui --> render
  gui --> session
  gui --> types
  xtask --> testkit
```

Rules: frontends use only engine, render, session, config, control (plus types); `dsp` has no I/O and no threads; `control` is toolkit-free; `types`, `dsp`, `session`, `engine` stay free of desktop-only assumptions; export runs the same `dsp::Chain` as playback.

## Still to write (sections 2 to 7 of M6-09d)

Threads and real-time rules, signal path, stems, sessions and config, testing, decisions index (ADRs 0001 to 0008). TODO(verify): everything not above.
