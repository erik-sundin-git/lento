<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# State (read first; ≤ 40 lines)

One row per open branch or run; the leader updates it on every state change. Decisions and
follow-ups: `M7.md` (newest at the end). Closed rows: `M7-archive.md`, `M4-archive.md`.

_2026-12-28 handover._ Qt switch Q18 merged. M7-28 landed on master (Qt) and release/1.0 (egui).
**Concurrent work:** Codex merged Q19 into `master` in `/home/erik/lento`.
Claude handles `release/1.0` in `/home/erik/lento-wt/M7-13`. Keep separate checkouts and share
updates in `/home/erik/lento/docs/milestones/STATE.md`.
Check `$XDG_RUNTIME_DIR/lento-progress/*.txt` before starting another heavy build.

| # | Item | Where | Next step |
|---|---|---|---|
| 34 | **Qt 6 GUI rewrite (M7 priority 1)** | master | Through Q19 merged. Plan: `docs/research/qt6-rewrite-plan.md` §9 |
| 46 | M7-28 recent song drag | master 818c27b, release/1.0 932da5e | Claude. egui: owner test passed 2026-12-28. Qt: CI run 52390502140; owner tests later. |
| 47 | Q19 KDE Flatpak and M7-13 screenshot | master | Merged Q19 (8e647c7) including M7-29. Full check green under Xvfb (7m43s), offline Cargo resolution verified. Flatpak build deferred per M6-04. |
| 48 | M7-29 Qt GUI follows the desktop palette (qt6ct/Stylix) | master 3041908 | Claude: landed; CI run 52394115621 finished. Merged into Q19 in b0c9c1d. |
| 49 | Q19 follow-up: Qt Fusion width binding loops | master a32bc3d | PR #4 merged; full Qt 6.12 checks and goldens green on retry (existing waveform gesture test failed once). |
| 52 | Q13 stage Escape routing | `agent/Q13-stage-escape` | Fix and regression test in PR; check Qt CI before merging. |
| 43 | Owner checks later | — | S4 Orca/Accerciser (`docs/research/qt-a11y-checklist.md`, approved for now); portal FileDialog on a real desktop; S7 native styles |
| 6 | batch checks | master | `m7b8` green 2026-12-22; `m7b10b` green 2026-12-22 (after Q23-Q26); CI `linux (qt)` green again (PR #3). After each batch also check CI on master |
| 19 | Public repo | — | ruleset `main` (targets the default branch): CI `linux (lint|test|qt)` required; admin bypass (direct pushes OK) |
| 51 | Q7 typed speed syntax and precision | `agent/Q7-typed-speed-ratio` | Isolated Qt probe green; full CI and goldens pending. |
| 40 | `release/1.0` | origin | Claude (since 2026-12-28), in `lento-wt/M7-13`; 1.0.0 at c831bbc pushed; full check and dry run 52393999153 finished (see chat result); next: the owner tags `v1.0.0`. Not merged into master since rc3: `flake.nix` conflicts there, keep `"master"` |
| 16 | M6-04b onnxruntime from source | `agent/M6-04b-onnxruntime-src` | deferred to M8+ (owner) |
| 17 | M6-10 AUR publishing | master | deferred to M8+ (owner) |
| 50 | Q10/M7-08 Swedish key names | `agent/M7-08-swedish-key-names` | Implementation and tests committed; check CI before merging. |

**Known flakes** (`.config/nextest.toml`): `export_playback` no-xrun (vps); render
`progress_comes_at_least_once_a_second`; `snapshot_light` lavapipe crash; control `playhead_live`.
Qt: the resize-edge and tst_loops test_9 flakes were fixed 2026-12-22 (5/5).

**Lessons (session 21):** give every agent that runs git its own worktree (S6 ran in the main
checkout and switched its branch). Never wait with `while pgrep -f "…"` (matches itself, never
ends). Kill stray weston/Xvfb from vps runs: they can hold `~/vps.lock`. The laptop suspends
for hours: check `date` after a long gap. Qt goldens are exact (distance-field text off in tests).

**Session end checklist:** this table current · `master` pushed · worktrees: master + open rows ·
`scripts/vps status` · battery checked.
