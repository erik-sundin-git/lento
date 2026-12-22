# CLAUDE.md

## Project
**Lento** (crates `lento-*`, binaries `lento` and `lento-gui`; renamed from the placeholder `slowdown` in M4-R) is an open-source, **clean-room** alternative to a commercial music slow-downer: practice software for musicians.
- It slows audio down or speeds it up without changing pitch.
- It shifts pitch, plays A-B loops, sets markers and has a speed trainer.
- It also has an EQ and export. (Karaoke/vocal removal was dropped by the owner.)
- It ships as a GUI (`lento-gui`) and a CLI (`lento`) that share one engine.
- It is Linux first and portable to macOS and Windows later.

**Status: M7 (Qt 6 GUI, then the next release).** Current state, open branches and next steps: `docs/milestones/STATE.md` (read first); milestone goals and decisions: `docs/milestones/M7.md`. Roadmap: `PLAN.md`. Background research: `docs/research/` (read only when an issue points to it).

## Stack
- Rust Cargo workspace. GUI: Qt 6 / QML through cxx-qt (`apps/gui`, ADR 0012; the egui GUI was removed in M7 Q18). CLI: clap + ratatui.
- Time-stretch: Rubber Band v3 (R3 finer by default, R3 short-window for slider drags and low-CPU use), behind a `Stretcher` trait. Signalsmith Stretch is the second engine.
- Decisions with measurements are in `docs/adr/` (0001 stretch, 0002 decoder, 0003 audio out, 0012 Qt 6 GUI; 0004 egui is superseded). Read the relevant ADR before touching that area.
- Decoding: Symphonia, with FFmpeg as an optional cargo feature.
- Audio output: cpal, behind an `AudioOutput` trait.
- License: **GPL-3.0-or-later**. Every source file gets an SPDX header.

## Layout (planned, see PLAN.md §4)
`crates/{types,decode,dsp,audio-out,analysis,session,engine,control,render,config,platform}`, `apps/{cli,gui}`, `tests/`, `docs/{spec,adr,legal,research}`, `packaging/`, `xtask/`.
- Frontends (`apps/*`) depend only on `engine`, `render`, `session`, `config` and `control`, never on `dsp` or `audio-out` directly.
- `control` is the toolkit-free action set shared by the GUI and the terminal player (ADR 0006).
- `dsp` has no I/O and starts no threads.
- Export (`render`) runs the same `dsp::Chain` as live playback.

## Context packs (read these, not the source)
`docs/api/<crate>.md` is a one-page summary per merged crate: public API, invariants, gotchas. Read the pack's `## Summary` for each crate you *use* (the rest of a pack only for the area you touch); open source files only for crates you *change*. When your PR changes a crate's public API, update its pack in the same PR.

## Commands
Commands:
- `cargo xtask check` runs everything CI runs (fmt, clippy, nextest + doctests, `cargo deny`, the vendor-name grep). Agents run `cargo xtask check --changed` (changed crates and their dependents); the orchestrator runs the full check once per merged batch (owner, 2026-12-01/02).
- **Time budget (owner, 2026-12-03):** build + tests (CI and the full `cargo xtask check`) take about 10–15 min. A change that pushes them past that is a bug to fix (slow tests, extra builds, cache misses).
- Progress: every `cargo xtask` run writes a one-line progress file (`$XDG_RUNTIME_DIR/lento-progress/<worktree>.txt`; vps runs: `scripts/vps status`). `lento-watch` (flake package, = `scripts/watch`) is a live terminal view (default), `--notify` sends a desktop notification every 5 min (host, vps, CI), `--once` prints one round (cheap status for Claude). Start it with each batch of runs (owner, 2026-12-03).
- Heavy runs go to the vps through `scripts/vps` (detached; `scripts/vps status`/`wait`/`fetch`); `scripts/housekeep.sh` removes merged worktrees. See `scripts/README.md`.
- direnv (`.envrc`: `use flake`, nix-direnv cache) loads the dev shell on `cd` after a one-time `direnv allow`; agent worktrees are not allowed and keep using `nix develop -c`.
- `nix develop` gives the toolchain and native libraries (NixOS: add any new tool or library to `flake.nix`, never install globally). Run one-off commands with `nix develop -c <cmd>`.
- `cargo nextest run -p lento-<crate>` (or `cargo test -p`) tests one crate (packages are `lento-<dir>`). `cargo run -p lento-cli -- render in.wav -o out.wav --speed 70%` renders a file (from M1).
- Tests run headless on a null audio backend. Don't rely on a real sound card in tests.
- **Keep tool output small.** `cargo xtask check` prints only failures and a summary. For other cargo commands use `-q` and filter, e.g. `cargo test -q -p lento-dsp 2>&1 | tail -20` or `| grep -E 'test result|FAILED|panicked|error'`. Never paste full build logs into your context.
- Qt GUI (`apps/gui`, package `lento-gui`, not in `default-members`): `cargo xtask check --part qt` runs its clippy, `qmllint` and tests; `--changed` includes it only when `apps/gui/`, `flake.*` or `Cargo.lock` change. Its tests run headless on Qt's `offscreen` platform. Goldens (exact) run under Xvfb with lavapipe: `xvfb-run -a -s "-screen 0 1920x1080x24 -dpi 96" env LENTO_QT_TEST_PLATFORM=xcb QSG_RHI_BACKEND=vulkan VK_DRIVER_FILES=$LAVAPIPE_ICD cargo nextest run -p lento-gui -E "test(golden)"` (re-record with `LENTO_QT_UPDATE_SNAPSHOTS=1`). The first Qt build in a new worktree takes about 4–5 min (the build cache is per worktree).
- `spikes/` holds throwaway prototypes, outside the workspace. **Gotcha:** `cargo new` or `cargo add` inside `spikes/` silently adds the project to the root `Cargo.toml` `members`, despite `exclude`. Revert that edit every time.

## Rules you must not break
1. **Clean room.** Work only from `docs/spec/`, public documentation and the research notes.
   - Never download, disassemble or decompile the original software.
   - Never copy its UI art, icons or text, and never get around its trial limits.
   - Tick the provenance checkbox on every PR.
2. **Trademarks.** Never put the commercial product's or its vendor's names (listed in `docs/legal/forbidden-names.txt`, the only place outside `docs/research/` that spells them out) or "clone" in code, crate or package names, the UI, or the docs, including this file and `PLAN.md`. The only exception is `docs/legal/` and `docs/research/`. CI greps for these names.
3. **Real-time safety.** Inside the audio callback and the DSP render thread:
   - no allocation, no locks, no syscalls, no logging, no panics
   - talk to the rest of the program only through lock-free queues, triple buffers or atomics
   - mark these functions `rt-critical`
   - tests wrap the callback in `assert_no_alloc`
   - Rubber Band R3 allocates heavily during its first `process()` calls, and `reset()` and R2's `set_time_ratio` also allocate. Create and warm up stretcher instances off the real-time threads, and swap them in.
4. **Audio correctness.** Store times as seconds of the original song. Remove each format's encoder silence at the start (encoder delay) when decoding. Crossfade loops in the source reader, before the stretcher; never reset the stretcher on a loop wrap.
5. **Dependencies.** A new crate or native library needs an ADR in `docs/adr/` and the human's approval, and it must have a GPL-3-compatible licence. Never use JUCE, Essentia, or non-free FFmpeg builds.
6. **Test data.** Only CC0, public-domain, CC-BY or CC-BY-SA audio may be committed, listed in the fixtures manifest. Prefer test signals generated by code.

## Workflow
- Branch `agent/<issue>-slug`, one issue per PR, about 400 changed lines or fewer. Write tests first, from the issue's acceptance criteria.
- Issue prompts name the exact spec IDs, ADR sections and files to read. Don't read whole folders (`docs/spec/`, `docs/research/`) unless told to.
- Compare reference audio renders within tolerances, never bit for bit. Updating them needs `cargo xtask golden-update` and a PR label.
- The human must approve changes to licences, dependencies, CI, this file, public engine API or ADRs, `docs/legal/` and `docs/spec/`, and release tags.
- **Autonomy between releases (owner, 2026-12-05):** the leader decides other open questions on its own, taking its recommended option, and records each choice in `docs/milestones/M<n>.md`. Before every release tag, the owner gets an exit test (checklist plus notification); tag only after it passes.
- Out of scope: Spotify or any streaming or DRM integration.
- Mobile (iOS/Android) is far off (PLAN.md M8): a paid app is planned and the desktop app stays free and GPL. Keep the door open, and build nothing for mobile now:
  - Keep `types`, `dsp`, `session` and `engine` free of desktop-only assumptions.
  - Keep the `Stretcher` trait able to run on Signalsmith Stretch (MIT) alone, the mobile engine. Rubber Band (GPL) stays desktop-only.
  - Outside contributions need a signed CLA before they are merged, so the owner can license the code for app stores.

## Agent orchestration (token budget)
- **Model per task.**
  - **Opus:** real-time code (`rt-critical`), `unsafe`/FFI, engine threading, DSP algorithms, and reviews of those.
  - **Sonnet:** CLI/config wiring, fixtures, render/IO plumbing, docs, single-pass reviews, small review fixes.
  - **Haiku:** mechanical edits (renames, tables, adding a test case to an existing pattern, test-only issues that follow an existing test file).
- **Review tiers.**
  - Issues labelled `rt-critical` or touching `unsafe`: an independent reviewer with a fresh context, up to 2 rounds.
  - Everything else: one review pass; the orchestrator fixes small findings directly instead of starting another agent round.
  - Docs-only and test-only changes: the orchestrator checks the diff, no reviewer.
  - Reviewer prompts are scoped to the diff plus the named spec IDs, with a capped reply length.
- **Token budget (owner, 2026-12-01).** The orchestrator greps first and names the exact files, functions and test files in each prompt, so agents don't explore. Agent and reviewer prompts follow `docs/workflow/agent-prompt.md` and `review-prompt.md` (the orchestrator fills only the slots). Closed issues go to `M<n>-archive.md`.
- **Leader and team (owner, 2026-12-03):** the main session is the leader agent. It runs a team of at most 4 Sonnet agents and 1 Opus agent at once (Haiku per the tiers above as well), and merges, checks and keeps `STATE.md`. The vps still takes one run at a time; other checks fall back to the host. Prefer one agent doing related issues back to back while its context is fresh. Don't resume an agent after a long break; start a fresh one with the context packs.
- **State lives in files, not chat:** `docs/milestones/STATE.md` (≤ 40 lines, one table row per open branch or run, updated on every state change) is the handoff; decisions and follow-ups go in `docs/milestones/M<n>.md`. Agents commit work in progress at least every ~100 lines, so a usage limit or reboot loses nothing.
- **Snapshots** are re-recorded once per merged batch (vps, or the host with lavapipe: both match since 2026-12-03), not per branch; agents list the snapshot tests their change breaks.
- **Tests:** one integration-test binary per crate (`crates/<crate>/tests/<crate>/main.rs`, `apps/<app>/tests/<app>/main.rs`, with modules; new tests go into a module, never a new `tests/*.rs` file). Known flaky tests are listed in `.config/nextest.toml` (retried once, owner-approved list). Flake runs: never more than 5 idle + 5 under load per crate (owner, 2026-12-03).
