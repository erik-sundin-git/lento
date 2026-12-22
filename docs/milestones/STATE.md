<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# State (read first; ≤ 40 lines)

One row per open branch or run; the leader updates it on every state change. Decisions and
follow-ups: `M7.md` (newest at the end). Closed rows: `M7-archive.md`, `M4-archive.md`.

_Session 22 (2026-12-22, resumed from the session 21 handover)._ Qt rewrite W1–W3 + S6, Q15,
Q16 merged; Q21 merged at handover. Last full batch check `m7b8` green (before Q15/Q16/Q21).

| # | Item | Where | Next step |
|---|---|---|---|
| 34 | **Qt 6 GUI rewrite (M7 priority 1)** | main | Q17 + Q20 merged session 22. Then full batch check `m7b9` (vps), then Q18 switch (owner: parity audit, delete egui, docs, CLAUDE.md), Q19 Flatpak + M7-13 screenshots. Plan: `docs/research/qt6-rewrite-plan.md` §9 |
| 45 | Qt parity gaps before Q18 | main | Q23-Q26 merged; `m7b10b` green + CI green 2026-12-22. **Q18 waits for owner approval** (deletes egui, edits CLAUDE.md) |
| 46 | Q27 Qt UI scale (Sonnet) | `agent/Q27-qt-ui-scale` (agent worktree) | owner screenshot at 200%: unscaled menu/small buttons, transport overflow, drawer clipping, elided tabs, tall recent rows; + dark-mode palette from LentoStyle (light controls); new 200% golden + bounds test; blocks Q18 |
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
