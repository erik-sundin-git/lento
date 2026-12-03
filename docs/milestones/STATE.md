<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# State (read first; ≤ 40 lines)

One row per open branch or run. The orchestrator edits a row on every state change, so a new
session (after a usage limit, a reboot or a break) resumes from this table alone. Milestone goals,
owner decisions and design notes: `M4.md`. Closed work: `M4-archive.md`.

_Updated 2026-12-03 (session 13)._ Milestone **M4** (exit test, then tag `v0.2.0`, pre-approved).

**Session 13 (2026-12-03).** Goal: CI 10–15 min, then the M4 exit steps below. Leader agent with up to 4 Sonnet + 1 Opus agents (owner, 2026-12-03).

| # | Item | Where | Next step |
|---|---|---|---|
| 1 | CI ≤ 10–15 min | cache never saved (path had '..'), fixed `d382308`; dsp `gap::beats_keep_time_across_the_gap` + `loop_reader::beat_and_pass_length_hold_across_the_wrap` fail on every CI run (2 ms R3 onset asserts; pass on vps/host) | next CI run prints the assert text (xtask keeps panic lines now) → decide |
| 3 | vps timing noise | `system_clock_smoke`, `playhead_live` 5 ms failed once on the vps (host green) | watch; vps vCPU stalls (owner 2026-11-26: rerun, don't fix) |
| 4 | Host snapshot determinism | done: host lavapipe check (2026-12-03) passed every vps-recorded snapshot within kittest's threshold | host re-records allowed |
| 6 | Slow tests: all merged (gui `c732793`, render `45b7b66`, dsp/engine `33bb813`, audits updated) | vps `batch6` (full check of the batch) | green → flake runs 5 idle + 5 load (engine, render, control), 3 idle (dsp) |
| 7 | Progress reports: merged `d25619c`; `scripts/watch` running | — | — |

Lessons this session: vps jobs must build from one fixed dir (`~/work`, done in `scripts/vps`); the sccache server is restarted per job; never put backticks in the `scripts/vps` job heredoc; `cargo test` without `--no-fail-fast` stops at the first failing binary (bad timings).

**After the batch check is green:** push `main`; 20× idle + load flake runs (`dsp`, `engine`,
`render`, `control`); drawer frame-time probe (`apps/gui/tests/timings.rs`, `#[ignore]`); owner's
exit test; tag `v0.2.0`.

**Known flakes** (rerun, don't fix; retried once by nextest, `.config/nextest.toml`):
`export_playback` no-xrun on the vps; `render background::progress_comes_at_least_once_a_second`;
`snapshot_light` lavapipe crash (once).

**Session end checklist:** this table current · `main` pushed · `scripts/housekeep.sh` run ·
vps runs listed in `scripts/vps status` · battery checked.
