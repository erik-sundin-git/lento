<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# State (read first; ≤ 40 lines)

One row per open branch or run. The orchestrator edits a row on every state change, so a new
session (after a usage limit, a reboot or a break) resumes from this table alone. Milestone goals,
owner decisions and design notes: `M5.md`. Closed work: `M5-archive.md` / `M4-archive.md`.

_Updated 2026-12-10 (session 16)._ M4 done (`v0.2.0`). Milestone **M5** (stems): `M5.md`.

**Session 15 (2026-12-09/10):** merged M5-05, 07, 08a/b/c, 11, 12, 15, 16 (all reviewed; owner approved the M5-07 API, SPEC-CLI-023, retry entry). Batch checks m5b2, m5b3 green; m5b4/m5b5 red on the control cancel test (fake separator: whole-song copy, then `vec![v; n]` memcpy of 212 MB per stem; both fixed on main) + engine neutral flake. Owner: merge on a `merge` verdict without asking.

| # | Item | Where | Next step |
|---|---|---|---|
| 1 | Batch check `m5b7` (main 71d0501: M5-17 + M5-08d) | vps | red only on engine `neutral_stems_play_the_song` (1075/1076 pass); retry entry restored. Next batch after M5-09a confirms |
| 2 | M5-09a GUI stems: split/progress/cancel, mixer strip, model download (Sonnet) | `agent/m5-09a-gui-stems` (worktree `agent-a8ea81ddf376c362c`) | review: fix then merge (cached-stems load on UI thread, split not cancelled when job dropped, minors); agent fixing. 13 tab-strip snapshots to re-record; then M5-09b GUI export with the stem mix (same agent if fresh) |
| 3 | M5-17 reopened (Opus) | `agent/m5-17b-neutral-stems` (worktree agent) | running: diagnose + verify on the vps (tags `m517-*`), then drop the retry entry |
| 4 | Owner decisions pending | — | none |
| 5 | Queue | — | M5-09b (GUI export with stems), then M5 AC audit (`M5-ac-audit.md`), flake runs, exit test (incl. owner listening check M-TR: trainer chime, M5-10 found no defect) |

Follow-ups (M5.md): M5-11 44.1 kHz only (share render's resampler), cancel ≤ ~0.7 s, htdemucs_ft RAM check, 97 s CPU/audio-min on vps; CLI: session-mix base for `render --stems` untested, `stems list` probes known models only, Ctrl-C paths untested.

Lessons: worktree-isolated agents may leave work on `worktree-agent-<id>`: name `agent/<issue>` in the prompt (works) and check `git worktree list` before merging; merge, verify, then clean up in a separate command (never `branch -D` with the merge). Never chain `git merge && … ; git commit -a`. Test fakes that allocate per stem: `vec![v; n]` clones (real memcpy) — use `(0..n).map(|_| vec![..])`.
Lessons session 14: vps jobs build from one fixed dir (`~/work`); sccache restarted per job; no backticks in the `scripts/vps` heredoc; `cargo test` needs `--no-fail-fast`. `scripts/housekeep.sh` is a dry run without `--yes`.

**Known flakes** (retried once by nextest, `.config/nextest.toml`): `export_playback` no-xrun (vps);
render `progress_comes_at_least_once_a_second`; `snapshot_light` lavapipe crash; control `playhead_live`;
engine `stems_tests::neutral_stems_play_the_song` (owner OK 2026-12-10; M5-17 reopened).

**Session end checklist:** this table current · `main` pushed · worktrees: main + the 2 paused ·
vps runs listed in `scripts/vps status` · battery checked.
