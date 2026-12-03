<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# State (read first; ≤ 40 lines)

One row per open branch or run. The orchestrator edits a row on every state change, so a new
session (after a usage limit, a reboot or a break) resumes from this table alone. Milestone goals,
owner decisions and design notes: `M4.md`. Closed work: `M4-archive.md`.

_Updated 2026-12-03 (session 13)._ Milestone **M4** (exit test, then tag `v0.2.0`, pre-approved).

**Session 13 (2026-12-03).** Goal: CI 10–15 min, then the M4 exit steps below. Leader agent with up to 4 Sonnet + 1 Opus agents (owner, 2026-12-03).

| # | Item | Where | Next step |
|---|---|---|---|
| 1 | CI ≤ 10–15 min | first green run with a saved cache (`dcbe185`, cold: lint 12.9 m, test 37.5 m); dsp 2 ms tests passed | next push = first warm run: read timings |
| 3 | vps timing noise | `system_clock_smoke`, `playhead_live` 5 ms failed once on the vps (host green) | watch; vps vCPU stalls (owner 2026-11-26: rerun, don't fix) |
| 4 | Host snapshot determinism | done: host lavapipe check (2026-12-03) passed every vps-recorded snapshot within kittest's threshold | host re-records allowed |
| 6 | Flake runs done (`M4.md`): 28/29 green, 1 vps-stall failure of control `playhead_live` (idle run 1) | — | owner: add `playhead_live` to the retry list? then the owner exit test |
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
