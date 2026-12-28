<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# State (read first; ≤ 40 lines)

One row per open branch or run; the leader updates it on every state change. Decisions and
follow-ups: `M7.md` (newest at the end). Closed rows: `M7-archive.md`, `M4-archive.md`.

_Session 22 (2026-12-22) handover._ Q17, Q18 (switch: the Qt app is `lento-gui` in `apps/gui`,
egui gone), Q20, Q22–Q27 merged. Branch `main` renamed to `master` (owner, 2026-12-28). Next: Q19 Flatpak + M7-13 screenshots.

| # | Item | Where | Next step |
|---|---|---|---|
| 34 | **Qt 6 GUI rewrite (M7 priority 1)** | master | Q18 merged; next Q19 Flatpak + M7-13 screenshots. Plan: `docs/research/qt6-rewrite-plan.md` §9 |
| 45 | Q18 switch | master | merged 2026-12-22; `q18a` + CI on master green |
| 43 | Owner checks later | — | S4 Orca/Accerciser (`docs/research/qt-a11y-checklist.md`, approved for now); portal FileDialog on a real desktop; S7 native styles |
| 6 | batch checks | master | `m7b8` green 2026-12-22; `m7b10b` green 2026-12-22 (after Q23-Q26); CI `linux (qt)` green again (PR #3). After each batch also check CI on master |
| 19 | Public repo | — | ruleset `main` (targets the default branch): CI `linux (lint|test|qt)` required; admin bypass (direct pushes OK) |
| 40 | `release/1.0` | origin | owned by the peer session "Lento 1.0.0-rc1 notes" (rc2/rc3); it merges release/1.0 into master from time to time |
| 16 | M6-04b onnxruntime from source | `agent/M6-04b-onnxruntime-src` | deferred to M8+ (owner) |
| 17 | M6-10 AUR publishing | master | deferred to M8+ (owner) |

**Known flakes** (`.config/nextest.toml`): `export_playback` no-xrun (vps); render
`progress_comes_at_least_once_a_second`; `snapshot_light` lavapipe crash; control `playhead_live`.
Qt: the resize-edge and tst_loops test_9 flakes were fixed 2026-12-22 (5/5).

**Lessons (session 21):** give every agent that runs git its own worktree (S6 ran in the main
checkout and switched its branch). Never wait with `while pgrep -f "…"` (matches itself, never
ends). Kill stray weston/Xvfb from vps runs: they can hold `~/vps.lock`. The laptop suspends
for hours: check `date` after a long gap. Qt goldens are exact (distance-field text off in tests).

**Session end checklist:** this table current · `master` pushed · worktrees: master + open rows ·
`scripts/vps status` · battery checked.
