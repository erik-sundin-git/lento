# ADR 0005: Sessions keyed by BLAKE3, terminal player with ratatui and crossterm

- Status: accepted (owner approved the dependencies, 2026-11-11)
- Date: 2026-11-11

## Context
M2 adds per-song sessions and the `slowdown play` terminal player (PLAN.md M2).

Sessions are the shared contract between the CLI and the GUI. `t3-a2` §3 asks for these:
- one JSON file per song
- a content key, so that renaming or moving a file keeps its settings
- atomic writes
- unknown fields preserved
- a version integer with migrations

`t4-a2` §5 proposed xxh3 and TOML instead. PLAN.md §2 settled on JSON and BLAKE3.

The terminal player needs a widget and layout library, and a backend for raw keys and the
alternate screen, that works at 80×24 and over SSH (`t4-a2` §3). It also needs a headless test
backend for snapshot tests.

## Decision
- **Session key: `blake3`** (1.8.x, CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception).
  - `fast_id` = BLAKE3 over the first MiB, the last MiB and the file size (little-endian u64).
    A file of 2 MiB or less is hashed whole.
  - The optional full `content_hash` uses the same crate.
  - We choose BLAKE3 over xxh3 for these reasons:
    - It is a cryptographic hash, so collisions between different songs are not a practical concern for a key that is never verified against the audio.
    - It is fast enough: SIMD, roughly 1 GB/s or more on one core, so 2 MiB costs about 2 ms.
    - One crate serves both ids.
- **Session format: JSON via `serde`/`serde_json`.** These crates are already in the workspace through `config` and `cli`.
  - The layout follows `t3-a2` §3, with `"format": "slowdown-session"`.
  - Files live under `$XDG_DATA_HOME/slowdown/sessions/<hh>/<fast_id>.json`, and `SLOWDOWN_SESSION_DIR` overrides the directory.
  - Atomic writes use std only: a temp file in the same directory, then `sync_all`, then `rename`.
  - `tempfile` stays a dev-dependency.
- **Terminal UI: `ratatui` 0.29 (MIT) with `crossterm` 0.28 (MIT).**
  - `crossterm` is pinned to the version ratatui 0.29 depends on, so the tree has one copy.
  - ratatui 0.30 is not used yet. `cargo add` resolves 0.29 under our `rust-version = 1.85`. Moving to 0.30 is a version bump, not a new decision.
  - ratatui's `TestBackend` renders to a buffer for `insta` snapshots, with no terminal needed. That fits the "tests run headless" rule.
  - crossterm works on Linux, macOS and Windows consoles, which matches the portability goal.
- Only `apps/cli` depends on `ratatui` and `crossterm`. Only `crates/session` depends on `blake3`.

## Consequences
- `cargo deny check licenses` passes with the existing allow list. No new licence is added.
- The three crates add 52 entries to `Cargo.lock`. About 15 of them are Windows-only shims. The rest include `cassowary`, `lru`, `strum`, `compact_str`, `parking_lot`, `signal-hook` and `unicode-width`. `cargo deny` accepts all of their licences. Build time for `slowdown-cli` goes up a little. The GUI and the engine are not affected.
- A session that keys by `fast_id` can collide when two files have identical first and last MiB and the same size, but different middles. That is very unlikely for real songs. When the full `content_hash` disagrees, the relink logic (M2-03b) treats the stored session as a candidate, not a match.
- The TUI must restore the terminal on panic and on `q`, with a guard that leaves the alternate screen and raw mode.
- Key reading runs on the UI thread. Nothing in `ratatui` or `crossterm` touches the audio threads.

## Evidence
- `cargo deny check licenses`: ok after adding the three crates (2026-11-11).
- `cargo tree -i crossterm -p slowdown-cli`: a single `crossterm v0.28.1`.
- Sources: `docs/research/t3-a2-architecture.md` §3, `docs/research/t4-a2-cli.md` §3 and §5, and PLAN.md §2.
