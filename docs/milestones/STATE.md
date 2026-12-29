<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# State (read first; ≤ 40 lines)

One row per open branch or run; the leader updates it on every state change. Decisions and
follow-ups: `M7.md` (newest at the end). Closed rows: `M7-archive.md`, `M4-archive.md`.

_2026-12-29 handover._ Codex is the only active agent. Qt development continues on master.
The owner tagged v1.0.0 on the egui release branch.
Check `$XDG_RUNTIME_DIR/lento-progress/*.txt` before starting another heavy build.

| # | Item | Where | Next step |
|---|---|---|---|
| 52 | M7-30 Qt dialogs and drawer bounds | `agent/M7-30-qt-layout` | Integrated PR #6 at b4a0c60. All 153 GUI tests and QML lint passed under Xvfb. |
| 34 | **Qt 6 GUI rewrite (M7 priority 1)** | master | Through Q19 merged. Plan: `docs/research/qt6-rewrite-plan.md` §9 |
| 46 | M7-28 drag to playlist | master 818c27b, release/1.0 932da5e | Owner tested egui. Qt check pending. |
| 43 | Owner checks later | — | S4 Orca/Accerciser (`docs/research/qt-a11y-checklist.md`, approved for now); portal FileDialog on a real desktop; S7 native styles |
| 6 | batch checks | master | CI 52451362411 green after PR #6. Check CI after each merged batch. |
| 19 | Public repo | — | ruleset `main` (targets the default branch): CI `linux (lint|test|qt)` required; admin bypass (direct pushes OK) |
| 53 | M7-14 acceptance audit | `agent/M7-14-acceptance-audit` on M7-30 | See [exit checklist](M7-ac-audit.md). Full workspace and Qt checks green locally, generated report passed. VPS SSH rejected the key. |
| 40 | `release/1.0` | c831bbc | v1.0.0 release run 52397551146 green. Release metadata still needs integrating into master. Keep the Qt GUI and master flake label. |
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
