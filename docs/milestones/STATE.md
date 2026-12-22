<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# State (read first; ≤ 40 lines)

One row per open branch or run; the leader updates it on every state change. Decisions and
follow-ups: `M7.md` (newest at the end). Closed rows: `M7-archive.md`, `M4-archive.md`.

_Session 22 (2026-12-22) handover._ Q17, Q20, Q22–Q27 merged; CI green on main. Q18 approved and
running: if the agent is gone, check `../asdcp-wt/Q18-switch` (`git log`), finish its steps
(M7.md 2026-12-22 Q18 entry), then leader: CLAUDE.md + ADR 0012 status, full check (vps), merge.

| # | Item | Where | Next step |
|---|---|---|---|
| 34 | **Qt 6 GUI rewrite (M7 priority 1)** | main | Q18 switch running (row 45), then Q19 Flatpak + M7-13 screenshots. Plan: `docs/research/qt6-rewrite-plan.md` §9 |
| 45 | Q18 switch (owner approved 2026-12-22) | `agent/Q18-switch` | Sonnet agent: delete egui, rename + move Qt app to `apps/gui` as `lento-gui`, CI/xtask/flake/packaging/docs; then leader edits CLAUDE.md + ADR 0012 status, batch check |
| 43 | Owner checks later | — | S4 Orca/Accerciser (`docs/research/qt-a11y-checklist.md`, approved for now); portal FileDialog on a real desktop; S7 native styles |
| 6 | batch checks | main | `m7b8` green 2026-12-22; `m7b10b` green 2026-12-22 (after Q23-Q26); CI `linux (qt)` green again (PR #3). After each batch also check CI on main |
| 19 | Public repo | — | ruleset `main`: CI `linux (lint|test|qt)` required; admin bypass (direct pushes OK) |
| 40 | `release/1.0` | origin | owned by the peer session "Lento 1.0.0-rc1 notes" (rc2/rc3); it merges release/1.0 into main from time to time |
| 16 | M6-04b onnxruntime from source | `agent/M6-04b-onnxruntime-src` | deferred to M8+ (owner) |
| 17 | M6-10 AUR publishing | main | deferred to M8+ (owner) |

**Known flakes** (`.config/nextest.toml`): `export_playback` no-xrun (vps); render
`progress_comes_at_least_once_a_second`; `snapshot_light` lavapipe crash; control `playhead_live`.
Qt: the resize-edge and tst_loops test_9 flakes were fixed 2026-12-22 (5/5).

**Lessons (session 21):** give every agent that runs git its own worktree (S6 ran in the main
checkout and switched its branch). Never wait with `while pgrep -f "…"` (matches itself, never
ends). Kill stray weston/Xvfb from vps runs: they can hold `~/vps.lock`. The laptop suspends
for hours: check `date` after a long gap. Qt goldens are exact (distance-field text off in tests).

**Session end checklist:** this table current · `main` pushed · worktrees: main + open rows ·
`scripts/vps status` · battery checked.
