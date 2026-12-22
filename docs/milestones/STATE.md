<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# State (read first; ≤ 40 lines)

One row per open branch or run. The orchestrator edits a row on every state change, so a new
session (after a usage limit, a reboot or a break) resumes from this table alone. Milestone goals,
owner decisions and design notes: `M5.md`. Closed work: `M5-archive.md` / `M4-archive.md`.

_Updated 2026-12-21 (session 20): 4 agents running (S0, M7-03, M7-06 review, M7-04 measure). Prev: session 19. Batch check `m6b11` green (deps, sv wording); vps `m6-04b-fp2` running (rebuild after vps reboot)._ M4 done (`v0.2.0`). **M5 done (`v0.3.0`, 2026-12-13).** Milestone **M6** (packaging + 1.0): `M6.md` (draft).

**Session 15 (2026-12-09/10):** merged M5-05, 07, 08a/b/c, 11, 12, 15, 16 (all reviewed; owner approved the M5-07 API, SPEC-CLI-023, retry entry). Batch checks m5b2, m5b3 green; m5b4/m5b5 red on the control cancel test (fake separator: whole-song copy, then `vec![v; n]` memcpy of 212 MB per stem; both fixed on main) + engine neutral flake. Owner: merge on a `merge` verdict without asking.

| # | Item | Where | Next step |
|---|---|---|---|
| 4 | Owner decisions pending | — | none (ADR 0010 wording, deny all-features, CLAUDE.md test layout approved 2026-12-17) |
| 19 | Public repo (D1) | — | public 2026-12-17; ruleset `main`: no deletion, no force push, CI `linux (lint|test|qt)` required (qt added 2026-12-21, owner), admin bypass (direct pushes OK) |
| 5 | M6-01 version 0.3.0 + CHANGELOG | main | done 2026-12-13 |
| 6 | batch checks | main | **m7b7 green** 2026-12-22 (vps; Qt W2 complete) |
| 9 | M6-09a user guide | main | merged 2026-12-17 (docs/user/, 10 pages) |
| 10 | M6-09d architecture docs | main | merged 2026-12-17 |
| 12 | M6-05 release tooling (ADR 0009) | main | merged 2026-12-17 (owner OK on release.yml); needs a batch check after m6b2 (`m6b3`) |
| 14 | M6-09e man pages | main | merged 2026-12-17 (`xtask man`, 49 pages; in dist tarball); covered by batch check `m6b4` |
| 20 | M6-13 GUI save-dialog fallback | main | merged 2026-12-18 (review fixes: no second dialog while one is pending; explicit read-only batch dir reported) |
| 21 | M6-07f last 4 CLI strings | main | merged 2026-12-18 |
| 22 | M6-12 AC audit + exit checklist | main | draft merged (`M6-ac-audit.md`); finalise after M6-04b + rc1 run; M6-14 first-run hint queued after M6-13 |
| 23 | M6-14 first-run hint (SPEC-GUI-031) | main | merged 2026-12-18 (review: merge; hint offered once per run; `gui.first_run_hint`, `EditValue::Bool` in config, leader OK) |
| 24 | lento-watch | main | merged 2026-12-18: new layout, stale vps runs; live view running/queued only (`--all` for the rest) |
| 25 | M6-15 portable release tarball | main | merged 2026-12-18 (dry-run workflow green, Debian 12 smoke test; review: merge; full check green) |
| 26 | M7 plan | main | `M7.md` approved 2026-12-18 (D1–D5, D7 as recommended; no spectrogram/chord lane) |
| 27 | M7-01 lead/backing vocal research | main | merged (`docs/research/vocals-lead-backing.md`); next: vps measurement, ADR 0011 draft |
| 28 | M7-05 beat/key analysis research | main | merged (`docs/research/beat-key-analysis.md`); decisions in M7.md; M7-06 after v1.0.0 |
| 30 | M7-12 M5 follow-ups | main | merged 2026-12-18 (cancel 10–21 ms with the real model; bound 250 ms) |
| 31 | ADR 0011 lead/backing | main | Accepted 2026-12-18; MODELS.md external table added |
| 35 | M7-03 nested stems | main | merged 2026-12-21 (owner OK on `StemTracks::nested`); follow-ups in M7.md → M7-04; batch check `m7b1` (host) after M7-06 + M7-03 |
| 36 | M7-06 beat/key analysis | main | merged 2026-12-21 (Opus review: fix then merge; bpm range guard fixed by leader); next: M7-07, M7-08 |
| 37 | M7-07 analysis on open | main | control/session merged 2026-12-21 (review: merge); next M7-07b frontend wiring; spec line `tempo.source` added (owner OK) |
| 38 | M7-04 lead/backing backend | main | merged 2026-12-21 (review: merge; owner OK `--stem`); GUI start of second pass → M7-10; batch check `m7b2` next |
| 39 | M7-09 `lento analyze` + M7-07b CLI wiring | main | merged 2026-12-21 (owner OK on analyze flag lines); GUI half of M7-07b open |
| 40 | M7-13 rc GUI notes | `release/1.0` 2fb2574, tag `v1.0.0-rc3` (owner, 2026-12-21) | rc3 exit test passed, tagged (SSH-signed, new key `erik@xps`). Done; forward-ported to main. Session "Lento 1.0.0-rc1 notes" closed: `release/1.0` goes back to the main leader. Next: `v1.0.0` when the owner calls it (release commit on `release/1.0` by hand: `xtask release` refuses non-main branches) |
| 32 | `release/1.0` branch | origin | cut from v1.0.0-rc1 for 1.0 fixes; owner evaluating rc1 |
| 33 | M7-04 prep: vps measurement | main (M7.md) | done 2026-12-21: default aufr33_viperx RoFormer, MDX-Net KARA_2 fast profile; next M7-04 backend (Sonnet) |
| 34 | **Qt 6 GUI rewrite (owner: M7 priority 1)** | main | W1 + W2 merged. W3 batch 1 running 2026-12-22 (4 Sonnet): Q4 merged, Q8 loops/markers (`agent/Q8-qt-loops-markers`, Opus review), Q9 trainer/mix (`agent/Q9-qt-trainer-mix`), Q11 export/settings (`agent/Q11-qt-export-settings`, Opus review), Q12 files/playlists (`agent/Q12-qt-files-playlists`); then Q10 (+M7-08/10), Q13 |
| 15 | M6-07e CLI error texts | main | merged 2026-12-17 (review: merge); owner: sv wording of `cli-err-*`; needs batch check `m6b8` |
| 16 | M6-04b onnxruntime from source (Flatpak) | `agent/M6-04b-onnxruntime-src` (pushed) | **deferred to M8+** (owner 2026-12-18); vps run `m6-04b-fp2` cancelled at step ~825/1181 (owner 2026-12-18) |
| 17 | M6-10 AUR | main | PKGBUILD merged; publishing **deferred to M8+** (owner 2026-12-18) |
| 18 | M6-09b README | main | merged 2026-12-17; screenshot moved to late M7 (owner 2026-12-17); README image commented out |
| 13 | M6-07a i18n plumbing (ADR 0010) | main | merged 2026-12-17; batch check `m6b2` running (vps) |
| 11 | M6-09c CLA + CONTRIBUTING | main | merged 2026-12-17 (CLA 1.0, owner) |

Follow-ups (M5.md): cancel ≤ ~0.7 s, htdemucs_ft RAM check, 97 s CPU/audio-min on vps; CLI: session-mix base for `render --stems` untested, `stems list` probes known models only, Ctrl-C paths untested.

Lessons: verify a flake fix where it fails (M5-17: host load runs passed, vps full suite did not). worktree-isolated agents may leave work on `worktree-agent-<id>`: name `agent/<issue>` in the prompt (works) and check `git worktree list` before merging; merge, verify, then clean up in a separate command (never `branch -D` with the merge). Never chain `git merge && … ; git commit -a`. Test fakes that allocate per stem: `vec![v; n]` clones (real memcpy) — use `(0..n).map(|_| vec![..])`.
Lessons session 14: vps jobs build from one fixed dir (`~/work`); sccache restarted per job; no backticks in the `scripts/vps` heredoc; `cargo test` needs `--no-fail-fast`. `scripts/housekeep.sh` is a dry run without `--yes`.

**Known flakes** (retried once by nextest, `.config/nextest.toml`): `export_playback` no-xrun (vps);
render `progress_comes_at_least_once_a_second`; `snapshot_light` lavapipe crash; control `playhead_live`.

**Next:** owner exit test PASSED 2026-12-18; owner tags `v1.0.0-rc1` (release workflow publishes); then `v1.0.0`. Flatpak/Flathub/AUR: M8+.

**Session end checklist:** this table current · `main` pushed · worktrees: main + the 2 paused ·
vps runs listed in `scripts/vps status` · battery checked.
