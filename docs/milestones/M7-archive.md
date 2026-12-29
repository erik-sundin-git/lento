<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# M7 archive: closed STATE rows

| # | Item | Where | Result |
|---|---|---|---|
| 5 | M6-01 version 0.3.0 + CHANGELOG | main | done 2026-12-13 |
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
| 32 | `release/1.0` branch | origin | cut from v1.0.0-rc1 for 1.0 fixes; owner evaluating rc1 |
| 33 | M7-04 prep: vps measurement | main (M7.md) | done 2026-12-21: default aufr33_viperx RoFormer, MDX-Net KARA_2 fast profile; next M7-04 backend (Sonnet) |
| 15 | M6-07e CLI error texts | main | merged 2026-12-17 (review: merge); owner: sv wording of `cli-err-*`; needs batch check `m6b8` |
| 18 | M6-09b README | main | merged 2026-12-17; screenshot moved to late M7 (owner 2026-12-17); README image commented out |
| 13 | M6-07a i18n plumbing (ADR 0010) | main | merged 2026-12-17; batch check `m6b2` running (vps) |
| 11 | M6-09c CLA + CONTRIBUTING | main | merged 2026-12-17 (CLA 1.0, owner) |
| 47 | Q19 KDE Flatpak and M7-13 screenshot | master | Merged Q19 (8e647c7) including M7-29. Full check green under Xvfb (7m43s), offline Cargo resolution verified. Flatpak build deferred per M6-04. |
| 48 | M7-29 Qt desktop palette | master 3041908 | CI 52394115621 green. |
| 49 | Q19 follow-up: Qt Fusion width binding loops | master a32bc3d | PR #4 merged; full Qt 6.12 checks and goldens green on retry (existing waveform gesture test failed once). |
| 50 | Q10/M7-08 Swedish key names | master 39e1668 | PR #5 merged, CI green. |
| 51 | Q7 typed speed syntax and precision | master 84ec0cc | PR #6 merged, CI 52451362411 green. |
