<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# State (read first; ≤ 40 lines)

One row per open branch or run. The orchestrator edits a row on every state change, so a new
session (after a usage limit, a reboot or a break) resumes from this table alone. Milestone goals,
owner decisions and design notes: `M5.md`. Closed work: `M5-archive.md` / `M4-archive.md`.

_Updated 2026-12-10 (session 16)._ M4 done (`v0.2.0`). Milestone **M5** (stems): `M5.md`.

**Session 15 (2026-12-09/10):** merged M5-05, 07, 08a/b/c, 11, 12, 15, 16 (all reviewed; owner approved the M5-07 API, SPEC-CLI-023, retry entry). Batch checks m5b2, m5b3 green; m5b4/m5b5 red on the control cancel test (fake separator: whole-song copy, then `vec![v; n]` memcpy of 212 MB per stem; both fixed on main) + engine neutral flake. Owner: merge on a `merge` verdict without asking.

| # | Item | Where | Next step |
|---|---|---|---|
| 1 | Batch check `m5b11` (main after export snapshot race fix + fmt; m5b10 stopped at fmt) | vps | running (m5b9 red only on `export_panel::snapshot_dark`: Space before auto-play started playback; fixed) |
| 2 | Audit gap fixes M5-18/19/20 + M5-17 | main | **all merged** 2026-12-10 (M5-18 real model verified on the vps at 44.1/48 kHz) |
| 4 | Owner decisions pending | — | none |
| 5 | M5 AC audit | `docs/milestones/M5-ac-audit.md` (merged) | gaps G1–G11 assigned (M5.md); G11 fixed; then batch check, flake runs, exit test (checklist at the end of the audit; incl. M-TR trainer chime) |

Follow-ups (M5.md): cancel ≤ ~0.7 s, htdemucs_ft RAM check, 97 s CPU/audio-min on vps; CLI: session-mix base for `render --stems` untested, `stems list` probes known models only, Ctrl-C paths untested.

Lessons: verify a flake fix where it fails (M5-17: host load runs passed, vps full suite did not). worktree-isolated agents may leave work on `worktree-agent-<id>`: name `agent/<issue>` in the prompt (works) and check `git worktree list` before merging; merge, verify, then clean up in a separate command (never `branch -D` with the merge). Never chain `git merge && … ; git commit -a`. Test fakes that allocate per stem: `vec![v; n]` clones (real memcpy) — use `(0..n).map(|_| vec![..])`.
Lessons session 14: vps jobs build from one fixed dir (`~/work`); sccache restarted per job; no backticks in the `scripts/vps` heredoc; `cargo test` needs `--no-fail-fast`. `scripts/housekeep.sh` is a dry run without `--yes`.

**Known flakes** (retried once by nextest, `.config/nextest.toml`): `export_playback` no-xrun (vps);
render `progress_comes_at_least_once_a_second`; `snapshot_light` lavapipe crash; control `playhead_live`.

**Session end checklist:** this table current · `main` pushed · worktrees: main + the 2 paused ·
vps runs listed in `scripts/vps status` · battery checked.
