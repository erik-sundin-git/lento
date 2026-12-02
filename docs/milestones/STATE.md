<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# State (read first; ≤ 40 lines)

One row per open branch or run. The orchestrator edits a row on every state change, so a new
session (after a usage limit, a reboot or a break) resumes from this table alone. Milestone goals,
owner decisions and design notes: `M4.md`. Closed work: `M4-archive.md`.

_Updated 2026-12-02 (session 12)._ Milestone **M4** (exit test, then tag `v0.2.0`, pre-approved).

| Item | Branch / worktree | Status | Next step |
|---|---|---|---|
| **PAUSED 2026-12-03 (session usage limit)** | | | resume from this table |
| main | pushed? see `git status` | full check `batch5`: 982/984 pass | fix the 2 below, rerun `scripts/vps check . batchN`, push, confirm CI green |
| CLI race | `agent/race-fixes` (worktree under .claude/worktrees, may hold WIP) | agent stopped | `play::tests::quit_saves_the_session_and_no_session_does_not` fails 2/5 alone on the vps (real race, suspect M4-25 `restore()` extra commands); fix root cause |
| GUI export wait | same branch | agent stopped | `export_panel::exports_each_format_and_shows_the_suffixed_title` fails only under load: make `done()` wait on a condition (60 s) |
| speed A/B | vps runs `ab-old`, `ab-new` (may still run detached) | `scripts/vps log ab-old`/`ab-new`, lines `AB …` | compare; then tune dep opt-level; afterwards delete vps `/home/erik/tgt-ab-old`, `/home/erik/tgt-ab-new` and host worktree `.claude/worktrees/ab-old` |
| flaky list | — | owner question open | playlists `auto_advance_loads_the_next_track_with_its_own_session` (failed once) |
| host snapshot determinism, CLI test binaries (insta prefix) | — | not started | later |

**After the batch check is green:** push `main`; 20× idle + load flake runs (`dsp`, `engine`,
`render`, `control`); drawer frame-time probe (`apps/gui/tests/timings.rs`, `#[ignore]`); owner's
exit test; tag `v0.2.0`.

**Known flakes** (rerun, don't fix; retried once by nextest, `.config/nextest.toml`):
`export_playback` no-xrun on the vps; `render background::progress_comes_at_least_once_a_second`;
`snapshot_light` lavapipe crash (once).

**Session end checklist:** this table current · `main` pushed · `scripts/housekeep.sh` run ·
vps runs listed in `scripts/vps status` · battery checked.
