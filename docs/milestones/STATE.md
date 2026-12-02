<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# State (read first; ≤ 40 lines)

One row per open branch or run. The orchestrator edits a row on every state change, so a new
session (after a usage limit, a reboot or a break) resumes from this table alone. Milestone goals,
owner decisions and design notes: `M4.md`. Closed work: `M4-archive.md`.

_Updated 2026-12-02 (session 12)._ Milestone **M4** (exit test, then tag `v0.2.0`, pre-approved).

**PAUSED 2026-12-03 (session usage limit).** Goal in progress: the workflow plan (`docs/workflow/plan.md`, all owner-approved). Resume in this order:

| # | Item | Where | Next step |
|---|---|---|---|
| 1 | CLI race: `play::tests::quit_saves_the_session_and_no_session_does_not` fails 2/5 alone on the vps | worktree `.claude/worktrees/agent-ab4826dddf88de2b2` (agent stopped; one WIP commit, a test that tells the two causes apart, UNREVIEWED) | review its WIP; fix the root cause (suspect M4-25 `control::session::restore()` extra commands / quit-save order), no sleeps |
| 2 | GUI `export_panel::exports_each_format_and_shows_the_suffixed_title` fails only under load | same worktree | condition-based `done()` wait (60 s) in `apps/gui/tests/gui/`; same for scenario_m4 s14, playlists auto_advance |
| 3 | Full check, push, CI | main `9af9163` pushed; last vps check `batch5` 982/984 | `scripts/vps check . batchN` → green → push → `gh run list` must be green (first green since 2026-11-30) |
| 4 | Speed A/B | vps runs `ab-old`, `ab-new` (detached, may have finished) | `scripts/vps log ab-old 400 \| grep ^AB` (and ab-new); then tune `[profile.dev.package."*"] opt-level` (2 made a cold build ~5x slower; try 1 or only audio crates); record numbers in `docs/workflow/plan.md` |
| 5 | Cleanup | vps `/home/erik/tgt-ab-old`, `/home/erik/tgt-ab-new`; host `.claude/worktrees/ab-old` | delete (literal paths); `scripts/housekeep.sh --yes` |
| 6 | Host snapshot determinism | — | render GUI snapshots on the host with lavapipe, compare bytes with the vps PNGs; if equal, allow host re-records |
| 7 | CLI tests into one binary | `apps/cli/tests` (4 files) | needs insta snapshot names kept (`insta` prefix setting or rename `.snap` files) |
| 8 | Owner question | — | add playlists `auto_advance_loads_the_next_track_with_its_own_session` (failed once, 23 s) to the flaky list? |

Lessons this session: vps jobs must build from one fixed dir (`~/work`, done in `scripts/vps`); the sccache server is restarted per job; never put backticks in the `scripts/vps` job heredoc; `cargo test` without `--no-fail-fast` stops at the first failing binary (bad timings).

**After the batch check is green:** push `main`; 20× idle + load flake runs (`dsp`, `engine`,
`render`, `control`); drawer frame-time probe (`apps/gui/tests/timings.rs`, `#[ignore]`); owner's
exit test; tag `v0.2.0`.

**Known flakes** (rerun, don't fix; retried once by nextest, `.config/nextest.toml`):
`export_playback` no-xrun on the vps; `render background::progress_comes_at_least_once_a_second`;
`snapshot_light` lavapipe crash (once).

**Session end checklist:** this table current · `main` pushed · `scripts/housekeep.sh` run ·
vps runs listed in `scripts/vps status` · battery checked.
