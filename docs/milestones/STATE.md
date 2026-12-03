<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# State (read first; ≤ 40 lines)

One row per open branch or run. The orchestrator edits a row on every state change, so a new
session (after a usage limit, a reboot or a break) resumes from this table alone. Milestone goals,
owner decisions and design notes: `M4.md`. Closed work: `M4-archive.md`.

_Updated 2026-12-03 (session 13)._ Milestone **M4** (exit test, then tag `v0.2.0`, pre-approved).

**Session 13 (2026-12-03).** Goal in progress: the workflow plan (`docs/workflow/plan.md`, all owner-approved).

| # | Item | Where | Next step |
|---|---|---|---|
| 1+2 | Race fix: uncounted restore/`param_commands` params echoes undid a speed key (CLI quit-save test) and reset the export test's speed (GUI) | branch `agent/race-fixes` (worktree `agent-ab4826dddf88de2b2`), reviewed | vps run `race1` (10x the 3 tests + full check) green → merge, push, CI |
| 3 | Full check, push, CI | part of `race1` | `gh run list` must be green (first green since 2026-11-30) |
| 4 | Speed A/B | `ab-old` (99708c5): cold `--no-run` 1150 s, tests 590 s, dsp touch 444 s; `ab-new` (main) queued | record both in `docs/workflow/plan.md`; tune dep opt-level |
| 5 | Cleanup | vps `/home/erik/tgt-ab-new` after ab-new | delete; `scripts/housekeep.sh --yes` |
| 6 | Host snapshot determinism | — | lavapipe host render vs vps PNGs |
| 7 | CLI tests into one binary | `apps/cli/tests` (4 files) | keep insta snapshot names |
| 8 | Owner question | — | playlists `auto_advance_...` to the flaky list? (may be the same echo race; recheck after #1) |

Lessons this session: vps jobs must build from one fixed dir (`~/work`, done in `scripts/vps`); the sccache server is restarted per job; never put backticks in the `scripts/vps` job heredoc; `cargo test` without `--no-fail-fast` stops at the first failing binary (bad timings).

**After the batch check is green:** push `main`; 20× idle + load flake runs (`dsp`, `engine`,
`render`, `control`); drawer frame-time probe (`apps/gui/tests/timings.rs`, `#[ignore]`); owner's
exit test; tag `v0.2.0`.

**Known flakes** (rerun, don't fix; retried once by nextest, `.config/nextest.toml`):
`export_playback` no-xrun on the vps; `render background::progress_comes_at_least_once_a_second`;
`snapshot_light` lavapipe crash (once).

**Session end checklist:** this table current · `main` pushed · `scripts/housekeep.sh` run ·
vps runs listed in `scripts/vps status` · battery checked.
