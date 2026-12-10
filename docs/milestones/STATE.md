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
| 4 | Batch check `m5b6` (m5b5 failed: control cancel test again; fake `vec![v; n]` copy fixed) | vps | `scripts/vps status m5b6` |
| 6 | M5-07 engine stems | main | merged 2026-12-09 (rt review round 1: merge; API approved) |
| 7 | M5-15 | main | done 2026-12-09 (engine `click_times` already peak-refined: no change) |
| 8 | M5-16 shared 16-bit stems | main | merged 2026-12-09 (rt review round 1: merge) |
| 9 | M5-08 part 1: control stem-split facade | main | merged 2026-12-09 (review fixes by leader; full check green on host) |
| 10 | M5-11 ONNX backend | main | merged 2026-12-09 (review minors fixed by leader). Next: wire `OnnxSeparator` into control `Backend::Builtin` |
| 11 | M5-08 part 2: CLI stems commands | main | merged 2026-12-09 (review test fixes by leader; SPEC-CLI-023 added). Follow-ups: session-mix base untested, `stems list` probes known models, Ctrl-C untested |
| 12 | M5-08 part 3: built-in wiring + `stems download/models` | main | merged 2026-12-10 (review: merge). Spec text for download/models awaits owner OK |
| 13 | M5-17 load-proof engine neutral stems test (Opus) | `agent/m5-17-neutral-stems-loadproof` | agent running |
| 14 | M5-08 part 4: control mixer model/actions + `play` mixer (Sonnet) | `agent/m5-08d-play-mixer` | agent running |
| 5 | Queue | — | M5-08 CLI, M5-09 GUI (after M5-08d; includes M5-10: GUI sends the trainer chime) |

Lessons: agents spawned with worktree isolation may leave their work on `worktree-agent-<id>`, not `agent/<issue>`: check `git worktree list` before merging; merge, verify, then clean up in a separate step (never `branch -D` in the same command). Never chain `git merge && … ; git commit -a` (session 15 pushed a merge with conflict markers, fixed forward in the next commit).
Lessons session 14: vps jobs must build from one fixed dir (`~/work`, done in `scripts/vps`); the sccache server is restarted per job; never put backticks in the `scripts/vps` job heredoc; `cargo test` without `--no-fail-fast` stops at the first failing binary (bad timings).

**Next session:** start from the table; M4 issues go to `M4-archive.md` when M5 starts.

**Known flakes** (rerun, don't fix; retried once by nextest, `.config/nextest.toml`):
`export_playback` no-xrun on the vps; `render background::progress_comes_at_least_once_a_second`;
`snapshot_light` lavapipe crash (once). Engine `stems_tests::neutral_stems_play_the_song` (owner OK 2026-12-10; fix in M5-17).

**Session end checklist:** this table current · `main` pushed · `scripts/housekeep.sh` run ·
vps runs listed in `scripts/vps status` · battery checked.
