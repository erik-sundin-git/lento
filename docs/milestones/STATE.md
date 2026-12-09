<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# State (read first; ≤ 40 lines)

One row per open branch or run. The orchestrator edits a row on every state change, so a new
session (after a usage limit, a reboot or a break) resumes from this table alone. Milestone goals,
owner decisions and design notes: `M4.md`. Closed work: `M4-archive.md`.

_Updated 2026-12-09 (session 15)._ M4 done (`v0.2.0`). Milestone **M5** (stems): plan and issues in `M5.md`.

**Session 14 (2026-12-05):** exit3 full check green, flake3 green, CI green; `v0.2.0` tagged and pushed. Tooling fixes: `scripts/vps` copies `scripts/` into the devshell; `.direnv` skipped by the name grep and the vps sync. CI warm ≈ 10.5–15 min. Leader agent with up to 4 Sonnet + 1 Opus agents (owner, 2026-12-03).

| # | Item | Where | Next step |
|---|---|---|---|
| 1 | Merged: M5-01, 03 (spike, ADR 0008), 04 (`crates/stems`), 06 (session mix); export snapshots fixed (fixed base dir) | main | batch check `m5b1` green |
| 2 | M5-05 dsp stem mixer | main | merged 2026-12-09 (rt review round 1: merge; denormal floor fixed). Engine slot free for M5-07 |
| 3 | M5-12 model download | main | merged 2026-12-09 (review fixes: body budget, unique `.part`) |
| 4 | Batch check `m5b2` (M5-05 + M5-12) | vps | green 2026-12-09 |
| 6 | M5-07 engine stems (Opus rt → independent review; engine API needs owner OK) | `agent/m5-07-engine-stems` | done 25c2eff, full check green; rt review round 1 running; public API (engine, types, render, decode) awaits owner OK |
| 7 | M5-15 audible onsets in tests (Sonnet, test-only; engine `rt_tests.rs` deferred until M5-07 merges) | `agent/m5-15-audible-onsets` | agent running |
| 5 | Queue | — | M5-11 ONNX backend (Opus), M5-10 trainer chime, M5-08 CLI, M5-09 GUI, M5-15 part 2: engine `rt_tests.rs` after M5-07 |

Lessons: never chain `git merge && … ; git commit -a` (session 15 pushed a merge with conflict markers, fixed forward in the next commit).
Lessons session 14: vps jobs must build from one fixed dir (`~/work`, done in `scripts/vps`); the sccache server is restarted per job; never put backticks in the `scripts/vps` job heredoc; `cargo test` without `--no-fail-fast` stops at the first failing binary (bad timings).

**Next session:** start from the table; M4 issues go to `M4-archive.md` when M5 starts.

**Known flakes** (rerun, don't fix; retried once by nextest, `.config/nextest.toml`):
`export_playback` no-xrun on the vps; `render background::progress_comes_at_least_once_a_second`;
`snapshot_light` lavapipe crash (once).

**Session end checklist:** this table current · `main` pushed · `scripts/housekeep.sh` run ·
vps runs listed in `scripts/vps status` · battery checked.
