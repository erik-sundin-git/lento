<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# State (read first; ≤ 40 lines)

One row per open branch or run. The orchestrator edits a row on every state change, so a new
session (after a usage limit, a reboot or a break) resumes from this table alone. Milestone goals,
owner decisions and design notes: `M4.md`. Closed work: `M4-archive.md`.

_Updated 2026-12-03 (session 13)._ Milestone **M4** (exit test, then tag `v0.2.0`, pre-approved).

**Session 13 (2026-12-03).** Goal in progress: CI ≤ 10 min, then the workflow plan (`docs/workflow/plan.md`).

| # | Item | Where | Next step |
|---|---|---|---|
| 1 | CI under 10 min (owner goal, approved 2026-12-03: cache save on failure, mp3 in the main pass, lint/test parallel jobs, trim slow tests) | branch `agent/ci-speed` (worktree `.claude/worktrees/ci`), WIP commit: `xtask check --part lint\|test`, mp3 via `--features lento-render/mp3` | finish `ci.yml`: two jobs (`--part lint`, `--part test`), `actions/cache/restore` + `actions/cache/save` with `if: always()`; build + `cargo xtask check`; merge; compare warm CI timings |
| 2 | CI status | race fix merged `8ff9c2b`: first green CI since 2026-11-30 (45 min, cold: clippy 770 s, nextest 1385 s, mp3 350 s; cache was never saved before) | next run should restore the sccache cache |
| 3 | Dep opt-level A/B | vps run `ab-o1` on branch `agent/opt-level-1` (worktree `.claude/worktrees/opt1`) | `scripts/vps log ab-o1 60 \| grep -E "^AB\|FAILED"`; compare with `docs/workflow/plan.md` table; merge if cold build faster and tests not slower; delete vps `/home/erik/tgt-ab-o1` |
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
