# Plan: open-source music slow-downer (GUI + CLI)

Name: **Lento** (owner, 2026-11-25; the code still says `lento` until the rename issue M4-R, see `docs/milestones/M4.md`).
A clean-room, GPL-3.0-or-later alternative to a commercial music slow-downer. It is Linux first and portable to macOS and Windows later.

This plan combines 15 research drafts written by 5 agent teams. The drafts are in [`docs/research/`](docs/research/) and contain the details, numbers and sources. Where drafts disagreed, the resolution is recorded in §2.

---

## 1. Decisions already made

| Topic | Decision | Why |
|---|---|---|
| Approach | **Clean-room rebuild of the feature set. No decompilation.** | Decompiling for feature parity isn't covered by the DMCA §1201(f) or EU Art. 6 interoperability exceptions, and the hard part (DSP) is already solved by open-source libraries. Watching and testing the trial version as a user is allowed. See `t5-a3`. |
| Platforms | Linux first. CI builds macOS and Windows from day 1, but they aren't shipped yet. | User decision. |
| License | **GPL-3.0-or-later** | Rubber Band is GPL-2+, aubio and libKeyFinder are GPL-3, and GPL-3 is compatible with Apache-2.0 and LGPL-3 code. |
| Spotify | **Out of scope** | User decision. DRM and the Spotify terms also rule out processing its audio. |
| Phone remote | **Out of scope** | Owner decision, 2026-12-18. |
| Spectrogram view, chord lane | **Out of scope** | Owner decision, 2026-12-18. |
| Forking | **Don't fork.** Start fresh and lean on libraries. | PlayIt Slowly is GTK3 and unmaintained, and other candidates are far too large. See `t1-a2`. |

## 2. Technical stack (team recommendations, conflicts resolved)

| Layer | Choice | Fallback / notes |
|---|---|---|
| Language | **Rust** (Cargo workspace) | Two independent teams picked it (`t3-a1` scored it 91/95; `t4-a3` chose it for the waveform). Its type system rules out data races on the audio thread, and everything tests headless with `cargo test`. |
| GUI | **egui / eframe (wgpu)**, tested with `egui_kittest` | Runner-up: GTK4/libadwaita via gtk-rs. Only `apps/gui` would change. Rejected JUCE (AGPL on Linux, X11 only, no portals) and Slint (no custom drawing). |
| CLI | `clap` + `ratatui` for the terminal player | `t4-a2` |
| Time-stretch | **Rubber Band v3**, using the R3 "finer" engine for playback and export | **R3 short-window** while dragging the speed slider and in low-CPU mode. R2 is optional, and only with TransientsMixed, because its default "crisp" mode shifts sustained pitch by up to 34 cents. Instances are warmed up off the audio thread (R3 allocates heavily on its first calls). Signalsmith Stretch (MIT) is a second engine behind the `Stretcher` trait. See ADR 0001. |
| Decoding | **Symphonia 0.6** (pure Rust) by default, plus `symphonia-adapter-libopus` for Opus | We apply the AAC/MP4 edit-list trim and the Matroska end padding ourselves, and correct libopus's seek offset ourselves. **The optional FFmpeg feature** covers HE-AAC, WMA and rare formats. See ADR 0002. |
| Audio out | `cpal` 0.18 behind our own `AudioOutput` trait. Linux host order: **PipeWire → PulseAudio → ALSA** | Always use `BufferSize::Fixed(1024)` (21 ms at 48 kHz). Latency comes from callback timestamps. We detect xruns ourselves from the frame clock, and 500 ms without callbacks means the device is lost. See ADR 0003. |
| Buffering | **Decode the whole song into memory as f32** (~230 MB for a 10-minute stereo song at 48 kHz), with progressive start | Long files are stored as 16-bit or in an mmap'd temp file. |
| Threading | **The stretcher runs on a render-ahead DSP thread** (~50 ms lock-free ring buffer). The audio callback only copies and applies gain. | *Resolved conflict:* R3's CPU load comes in bursts (`t2-a1`). Measured worst blocks were 22 ms (R3) and 12.5 ms (R2) against a 10.7 ms budget, so there is **no in-callback mode** (ADR 0001). |
| Looping | The loop crossfade (equal-power, 5–20 ms) happens in the source reader **before** the stretcher, so the stretcher never resets on a loop wrap. | Every DSP draft agreed. |
| DSP order | decode → [stems] → loop reader → channel matrix → stretch/pitch → EQ → volume → limiter (-1 dBFS) → out | `t2-a3` |
| Sessions | One JSON file per song in `$XDG_DATA_HOME`, keyed by BLAKE3 `fast_id` (first and last MiB plus file size). An optional sidecar file sits next to the song. Times are stored as seconds of the original song. | `t3-a2`; the CLI and GUI share the same files. |
| Platform | `souvlaki` (MPRIS media keys), `directories` (XDG paths), `rfd` (portal file dialogs), `midir` (MIDI), `ashpd` (Wayland global shortcuts portal), Fluent (i18n), AccessKit (screen readers) | `t3-a3` |
| Packaging | GUI on **Flathub**. CLI as GitHub release binaries and `cargo install`, plus a Nix flake and an AUR package. | `t5-a2`. No telemetry, crash reports stay on the user's machine, and no AAC encoder is shipped. |
| Stems (M5) | HTDemucs **htdemucs (default) or htdemucs_ft, 4 stems** (vocals, drums, bass, other) over ONNX Runtime via `ort`; external `audio-separator` / `demucs` backends | See `docs/research/stems.md`. |
| Analysis (later) | aubio (beats), qm-dsp (downbeats), libKeyFinder (key) | Avoid Essentia (AGPL) and madmom (non-commercial models). |

## 3. Step-by-step plan

Each milestone ends with something that can be demoed. Issues are sized at one PR of **about 400 changed lines or fewer**, each with tests for its acceptance criteria (see §5).

### Phase 0: Decisions and groundwork (human plus 1–2 agents, a few days)
1. **Name:** ~~decide now~~ the placeholder `lento` stays until before 1.0. Candidates for later: Woodshed (`shed`), Lentando, Ritardo, Tardigrade (`tardi`), Earmill. **Never use the names in `docs/legal/forbidden-names.txt`, or "clone".**
2. **Legal checks:** ✅ the owner reviewed the EULA (no issues). The licence is GPL-3.0-or-later.
3. **Write the clean-room spec:** a spec-writer (a human, or an agent with no repo access) turns `t1-a1-feature-inventory.md` and black-box use of the trial into `docs/spec/*.md`, each with a `Sources:` footer. Coding agents read only `docs/spec/`.
4. **Ranges:** ✅ speed is 20–200%, pitch is ±12 semitones plus ±50 cents, and the EQ has 10 bands.

### M0: Skeleton, CI and technical spikes
- Set up the Cargo workspace (layout in §4), `rust-toolchain.toml`, the LICENSE and REUSE/SPDX headers, CLAUDE.md, and the PR template with clean-room and real-time safety checkboxes.
- Set up GitHub Actions:
  - fmt and clippy, with the real-time ban-list
  - tests on ubuntu-24.04, with build-only jobs on macOS and Windows
  - `cargo deny` licence checks
  - a grep that fails on the vendor names
- **Spikes,** each one a throwaway branch plus a decision record (ADR):
  1. Rubber Band bindings: our own bindgen wrapper, system library via pkg-config by default, opt-in `static` (ADR 0001 amendment). Measure R2 and R3 CPU and latency.
  2. Symphonia's coverage of the fixture formats, including Opus and M4A. Count the gaps.
  3. `cpal` on PipeWire: latency reporting and device hot-plug.
  4. An egui waveform at 60 fps for a 10-minute song, with a smooth playhead.
- **Exit:** CI is green, and four ADRs are merged. ✅ **Done 2026-11-09:** ADRs 0001–0004 are accepted, and the prototypes are in `spikes/`.

### M1: Core engine, driven from the CLI
- Crates `types`, `decode`, `dsp` (Stretcher trait plus the Rubber Band adapter), `audio-out`, `engine` (state machine, command and event channels, DSP thread, atomic position), `render`.
- `lento render in.mp3 -o out.wav --speed 70% --pitch -2st+15c`, and `lento info`.
- Remove each format's encoder silence at the start, with a regression test per format.
- Tests:
  - pitch is preserved within ±3 cents
  - duration within ±1 ms
  - a null test when no effect is applied
  - `assert_no_alloc` around the audio callback
  - fake audio device tests of the engine
- **Exit:** a batch of files renders at 70% speed and sounds right in a human listening test.

### M2: Loops, markers, sessions, terminal player
- A-B loops (crossfade in the source reader), with nudging in 1, 10 and 100 ms steps. Pre-roll, count-in and a gap between loop passes.
- Named markers, loop presets (slots 1–9), and the speed trainer (+X% every N loops).
- Beat-timed loops on a manual tempo grid (typed or tapped BPM, downbeat): loop points snap to beats or bars, and gap, pre-roll and count-in follow the grid (`SPEC-LOOP-030/031/032`). Automatic beat detection fills the same grid in M7+.
- The `session` crate: storage keyed by hash, migrations, atomic writes, sidecar mode.
- `lento play` as a ratatui terminal player with live keys, and `session show/set`.
- A loop-seam click detector test.
- **Exit:** the guitarist persona can learn a solo entirely from the terminal.

### M3: GUI MVP → **release 0.1**
- The eframe app:
  - the waveform widget (peak pyramid and column query in core code, the drawing as a thin layer)
  - transport controls and speed/pitch dials
  - drag on the waveform to create a loop
  - keyboard shortcuts (`t4-a1` map)
  - drag-and-drop to open files
  - settings restored per song
- The playhead estimator corrects for output and stretcher latency, and has a manual offset for Bluetooth.
- Dark, light and high-contrast themes. Controls are at least 44 px.
- **Exit:** MVP user stories S1–S8 from `t1-a3` pass. Tag 0.1 and ship CLI binaries plus a test Flatpak.

### M3B: GUI fixes after 0.1
- The owner's first hands-on findings: saved-loop delete, more than 9 loops, Open file, popover drags reaching the waveform. Issues in `docs/milestones/M3B.md`.

### M4: Matching the original's features
- 10-band EQ with presets, the channel matrix (L/R/mono/swap/invert), and the v1 parts of the limiter (volume to +12 dB, gain-reduction meter and clip light; the limiter itself is MVP, built in M1).
- Export to WAV, FLAC, Ogg, Opus and optionally MP3 (LAME), as a loop only or the whole song. `lento batch -j`.
- Stage mode, the loops and markers drawer, the trainer panel, rewind-on-stop and hold-to-play.
- Playlists (m3u/m3u8). The audio of video files through Symphonia (ADR 0002, ADR 0007; FFmpeg only later, for HE-AAC/WMA). Audio CDs after 1.0.
- **Exit:** user stories S9–S17 and S19 pass (S18 is M9, the last milestone; S13 is narrowed to the channel modes, as karaoke was dropped), and every v1 item in the feature inventory is checked off.

### M5: Built-in stem splitter and mixer (moved before 1.0 by the owner, 2026-11-16)
Design and options: [`docs/research/stems.md`](docs/research/stems.md).
- **Four stems: vocals, drums, bass, other.** The default model is **htdemucs** (fast: ~0.75× real time, 1.1 GB on a 4-core CPU); **htdemucs_ft** (best quality, ~3× real time, 5.7 GB) is opt-in (owner, 2026-12-07; ADR 0008).
- A `StemSeparator` trait. The built-in backend is HTDemucs ONNX graphs run through `ort` (`load-dynamic` with the system onnxruntime from the flake), with chunking and overlap-add.
- Optional external backends run the user's installed `audio-separator` (RoFormer models) or `demucs` CLI as a subprocess.
- Separation is a background job with progress and cancel. On a CPU it takes about 0.2–0.4× the song's length. Stems are cached per song as FLAC in `$XDG_CACHE_HOME`, keyed by `fast_id` and model.
- The models are downloaded on demand and checked by SHA-256, never bundled, and listed in `docs/legal/MODELS.md` (licence review: the training data was MUSDB18).
- The stem mixer sits right after decode: a gain, mute and solo per stem, then one sum into the existing chain. There is still one stretcher, and stems are held in RAM as 16-bit.
- Mix presets are saved in the session ("no bass", "drums + bass", "bass only", "no drums" and others), plus a mixer strip in the GUI.
- CLI: `lento stems split`, `render --stems "bass=0,drums=-6dB"`.
- Optional: import and export NI `.stem.mp4` files (the format Mixxx and Traktor use).
- **Design for more stems later (owner, 2026-12-03):** M5 ships four stems, but nothing may hard-code four. Stems are a list of named stems (not a fixed enum or array of 4) in the `StemSeparator` output, the cache key and layout, the mixer, the session presets, the GUI strip and `--stems`. A stem can itself be split again (e.g. vocals → lead + backing, see M7+), so the cache keys a stem by its parent and model. Tests use a fake separator with a number of stems other than four.
- **Exit:** a bassist can mute the bass on a song, slow it to 70% and play along, and export that mix.

### M6: Packaging and **release 1.0**
- Flathub submission, AppStream metadata, .desktop file and MIME types, the AUR package and Nix flake.
- release-please plus `dist`, an SBOM, and a GPL source tarball for each release.
- Accessibility: the waveform and loop handles expose roles and values, tested with Orca. Fluent translations. (Kept for 1.0 when hands-free moved after it, owner 2026-12-10.)
- User docs and man pages. Freeze the CLI flags and session format version 1.
- **Exit:** 1.0 is on Flathub.

### M7+: Further beyond the original (v2)
- BPM, beat and bar detection that fills the M2 tempo grid (loops already snap to it). Key detection, with the key shown before and after the pitch shift.
- More stem models (6-stem with guitar and piano) if quality improves.
- **More stems per song (owner, 2026-12-03; after 1.0):** split finer than the M5 four, first **lead vocals from backing vocals**, then more instrument parts where models allow. Likely a second pass over the vocals stem with a dedicated lead/backing model (e.g. a RoFormer karaoke model through the `audio-separator` backend), so the `StemSeparator` trait and the stem cache must allow more than four stems and nested splits. Model licences go through `docs/legal/MODELS.md` as in M5.
- Ports to macOS (notarised DMG) and Windows (SignPath signing, MSI, winget).
- **Late M7 (owner, 2026-12-17):** screenshots (`packaging/linux/screenshots/main.png`, 1600x900) for the README and the AppStream metainfo; moved out of M6.

### M8+: Flatpak, Flathub and AUR (owner, 2026-12-18)
- 1.0 ships as the GitHub release tarball and the Nix flake only. The AUR `PKGBUILD` stays in `packaging/aur/` (M6-10), unproven on Arch; publish it here.
- Moved out of M6. Kept: the manifest in `packaging/flatpak/` (on main, M6-04) and the onnxruntime source-build module on branch `agent/M6-04b-onnxruntime-src` (pushed). To do then: a full `flatpak-builder` run, Opus review (sandbox, onnxruntime), bench-check with the builtin FFT, the export save-dialog path through the portal (M6-13), screenshots (late M7), then the Flathub PR (old M6-11).

### M8+: Own lead/backing vocal model (owner, 2026-12-18; research first)
- Not in M7: M7 ships lead/backing through the external `audio-separator` tool (M7 D1). Revisit after the owner has heard it on real songs.
- First two cheap steps: (1) research which lead/backing training data (multitracks with separate lead and backing vocals) allows commercial use, since weights trained on non-commercial data could not ship (desktop or the paid mobile app); (2) a written cost estimate (data work, GPU hours, weeks of work) for training or fine-tuning (e.g. MIT htdemucs weights) a model, exported to ONNX like htdemucs.
- Only then a decision to build it; it needs an ADR, `docs/legal/MODELS.md` rows and the owner's approval.

### M8: Mobile apps (paid, far off; keep the door open only)
- Owner decision (2026-11-12): the desktop app stays free and GPL. A paid iOS/Android app (about 15–20 USD) may come much later.
- The stretch engine on mobile is **Signalsmith Stretch** (MIT) only. Rubber Band (GPL) is not used on mobile, so no commercial licence is needed.
- App Store terms conflict with GPL, so the owner licenses their own code to the store builds separately. That needs:
  - a CLA from every outside contributor, in place before the first outside contribution is merged;
  - only permissive (or commercially licensed) dependencies in the mobile build.
- Until then, nothing is built for mobile. Keep the core crates portable, and keep the `Stretcher` trait able to run on Signalsmith alone.

### M9: Hands-free control and desktop integration (last; owner, 2026-12-10)
Moved after 1.0, then to the end of the plan (owner, 2026-12-10); later milestones renumbered (old M8+ → M7+, M9 → M8).
- One shared `Command` type that every input maps to:
  - MIDI learn with templates (`midir`)
  - remappable keys, which covers keyboard-style page-turner pedals
  - raw USB pedals via `hidapi` (not available under Flatpak)
  - MPRIS media keys
  - global shortcuts through the Wayland portal or on X11
- `lento ctl` over a JSON-RPC Unix socket or D-Bus; this also keeps the app to a single instance.
- Additive after the 1.0 freeze: new flags (`play --headless`, `--input-ipc-server`), the `[keys]` remapping and IPC methods follow semantic versioning (minor release).
- **Exit:** a full practice session can be run with a foot pedal, without touching the laptop.

## 4. Repository layout

```
crates/  types decode dsp audio-out analysis session engine render config platform
apps/    cli (binary `lento`)   gui (binary `lento-gui`)
tests/   fixtures/ (signals generated by code + CC0/CC-BY clips in LFS, with a manifest)  integration/
docs/    spec/ (clean-room spec)  adr/  legal/  research/ (these 15 drafts)
packaging/ flatpak aur nix desktop
xtask/   check, dist, fixtures, golden-update
```
Frontends talk only to `engine` and `render`. `dsp` has no I/O and starts no threads. Export uses the same `dsp::Chain` code as playback.

## 5. How the agents work (build phase)

- **Team size: 4–5 coding agents working in parallel, plus a reviewer agent and a planner agent,** not 15. Suggested split from M1 onward:
  - Engine/DSP
  - I/O and sessions
  - CLI
  - GUI (from M3)
  - QA/CI, which writes the test harnesses ahead of the features
- Each agent has its own branch and worktree (`agent/<issue>-slug`) and writes tests first. `cargo xtask check` must pass, and the PR is a draft until it does.
- A separate reviewer agent (fresh context) reviews every PR. PRs labelled `rt-critical` get a second reviewer focused on real-time safety. At most 2 fix rounds, then escalate to the human.
- **The human approves:**
  - new dependencies and licence changes
  - CI and CLAUDE.md edits
  - public API changes and ADRs
  - `docs/legal/` and `docs/spec/`
  - release tags
- The human also does a weekly A/B listening test on the reference renders, because only a person can judge sound quality.
- Definition of done is in `t5-a3` §B6: tests pass, the real-time trap is clean, docs and the CHANGELOG are updated, the provenance checkbox is ticked, and there is no CPU regression over 5%.

## 6. Risks

| Risk | Mitigation |
|---|---|
| R3 delay (~0.1–0.2 s) makes the speed slider feel slow | Switch to R2 while dragging, then cross over to R3 after release |
| The drawn playhead drifts from what is heard | Latency-compensated estimator, a nightly loopback test, a manual offset |
| Symphonia format gaps | Optional FFmpeg feature, measured in M0 spike 2 |
| egui doesn't look native | Careful theming. GTK4 fallback; only the GUI crate changes. |
| AI-written code copies licensed code it has memorised, or touches trademarks | Clean-room spec, provenance checkbox, vendor-name grep, licence checks in CI |
| Stem-separation model licences | Download models on demand, track them in `docs/legal/MODELS.md`, legal review |

## 7. Human decisions (resolved 2026-11-09)
1. Name: keep the placeholder `lento` for now. Rename, with a trademark search, before 1.0.
2. EULA: reviewed by the owner. No issues for this project.
3. Ranges: speed is 20–200%, pitch is ±12 semitones plus ±50 cents, and the EQ has 10 bands.
4. Repository: local git repo for now. No remote yet.
