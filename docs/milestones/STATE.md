<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# State (read first; ≤ 40 lines)

One row per open branch or run. The orchestrator edits a row on every state change, so a new
session (after a usage limit, a reboot or a break) resumes from this table alone. Milestone goals,
owner decisions and design notes: `M4.md`. Closed work: `M4-archive.md`.

_Updated 2026-12-03 (session 13)._ Milestone **M4** (exit test, then tag `v0.2.0`, pre-approved).

**Session 13 (2026-12-03).** Goal in progress: CI ≤ 10 min, then the workflow plan (`docs/workflow/plan.md`).

| # | Item | Where | Next step |
|---|---|---|---|
| 1 | CI under 10 min (owner goal, approved 2026-12-03) | branch `agent/ci-speed` (worktree `.claude/worktrees/ci`): parallel lint/test jobs, cache save `if: always()`, mp3 in main pass, deps opt-level 1 | vps check `ci1` → green → merge, push, read the 2 CI job timings (2nd push = warm) |
| 2 | CI status | race fix merged `8ff9c2b`: first green CI since 2026-11-30 (45 min, cold: clippy 770 s, nextest 1385 s, mp3 350 s; cache was never saved before) | next run should restore the sccache cache |
| 3 | Dep opt-level A/B | done: opt 1 (cold 1156 s, tests 500 s), in `agent/ci-speed` | delete branch `agent/opt-level-1` + worktree `opt1` after merge |
| 4 | Slow tests | — | after warm CI: list the slowest via nextest, trim |
| 5 | Host snapshot determinism | — | lavapipe host render vs vps PNGs |
| 6 | CLI tests into one binary | `apps/cli/tests` (4 files) | keep insta snapshot names |
| 7 | Owner question | — | playlists `auto_advance_...` to the flaky list? (maybe the echo race, fixed in `8ff9c2b`; recheck) |

Lessons this session: vps jobs must build from one fixed dir (`~/work`, done in `scripts/vps`); the sccache server is restarted per job; never put backticks in the `scripts/vps` job heredoc; `cargo test` without `--no-fail-fast` stops at the first failing binary (bad timings).

**After the batch check is green:** push `main`; 20× idle + load flake runs (`dsp`, `engine`,
`render`, `control`); drawer frame-time probe (`apps/gui/tests/timings.rs`, `#[ignore]`); owner's
exit test; tag `v0.2.0`.

**Known flakes** (rerun, don't fix; retried once by nextest, `.config/nextest.toml`):
`export_playback` no-xrun on the vps; `render background::progress_comes_at_least_once_a_second`;
`snapshot_light` lavapipe crash (once).

**Session end checklist:** this table current · `main` pushed · `scripts/housekeep.sh` run ·
vps runs listed in `scripts/vps status` · battery checked.
