<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Workflow improvement plan (owner-approved 2026-12-02)

From three reviews (build speed, agent workflow, environment/CI). Measured on main before the
changes (vps, 4 cores): cold test build 303 s, whole test run 15 s, rebuild after a `dsp` edit 16 s.
Build time dominates, and every agent worktree and vps check started cold.

## Phase 0: now
- [x] CI green: smaller debug info, mold, free runner disk, sccache cache, cancel superseded PR runs,
      skip docs-only commits, bench on main only (`ci.yml`). CI had failed on every push since
      2026-11-30 (runner out of disk while linking).
- [x] `CARGO_INCREMENTAL=0` in agent worktrees and CI so sccache caches our own crates too.
- [x] nextest in `xtask check`; mp3 step limited to `--lib --test mp3`.
- [ ] `scripts/vps`: committed, detached runs (log + exit file), disk preflight, one dev shell,
      shared target. `scripts/housekeep.sh` for merged worktrees.

## Phase 1: after M4-25/26/27 merge
- [ ] Snapshots re-recorded once per merged batch, not per branch (agents list failing snapshots).
      Host check: the host (lavapipe) passes every vps-recorded snapshot (2026-12-03), so the
      host may re-record.
- [ ] One integration-test binary per crate (`tests/<name>/main.rs` + modules): GUI first, then
      engine, render, dsp.
- [ ] `cargo xtask check --changed`: changed crates + reverse dependents; full check per batch and in CI.
- [ ] Known flakes retried once by nextest, listed in `.config/nextest.toml`.

## Phase 2: process
- [ ] `## Summary` in every `docs/api` pack.
- [x] Prompt templates: `docs/workflow/agent-prompt.md`, `review-prompt.md` (WIP commits, 5-line status).
- [x] `docs/milestones/STATE.md` table replaces prose handoffs.
- [ ] Merge script (`Cargo.lock` auto-resolve, `check --changed`).

## Later
`xtask release` + draft-release workflow; measure audio-out default features in test builds;
replace fixed sleeps in engine/control tests with polling.

## Measurements: fair A/B (vps, 4 cores, own empty target, no sccache, 2026-12-03)
| Step | before (`99708c5`) | after (main `ac0f7b5`) |
|---|---|---|
| cold `cargo test --workspace --no-run` | 1150 s | 1439 s |
| `cargo test --workspace` | 590 s | 495 s (one failure, not named; plain `cargo test`) |
| `--no-run` after touching `dsp` | 444 s | 42 s |

The edit loop is ~10x faster. The cold build is slower, likely the deps' `opt-level = 2`;
`opt-level = 1` (same A/B): cold 1156 s, tests 500 s, `dsp` touch 53 s: the old cold time with
the new test time, so deps now build at 1.

## CI ≤ 10 min (owner, 2026-12-03)
- [x] Cache restore/save split, save `if: always()` (a red run kept no cache: every run was cold).
- [ ] ~~mp3 in the main pass~~: rejected, the workspace-wide feature changes the default build the CLI/GUI tests check (4 failures). mp3 clippy runs in the lint job, mp3 tests in the test job.
- [x] Lint and test as parallel matrix jobs (`cargo xtask check --part lint|test`).
- [ ] Trim the slowest tests once a warm run gives timings.

## Rejected
Committed bindgen output (drift), two vps locks (owner rule), parallel clippy + tests (cargo lock),
shared target dir on the host (blocks parallel agents).
