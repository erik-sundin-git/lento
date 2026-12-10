<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# State (read first; ≤ 40 lines)

One row per open branch or run. The orchestrator edits a row on every state change, so a new
session (after a usage limit, a reboot or a break) resumes from this table alone. Milestone goals,
owner decisions and design notes: `M5.md`. Closed work: `M5-archive.md` / `M4-archive.md`.

_Updated 2026-12-10 (session 15, **paused by owner**)._ M4 done (`v0.2.0`). Milestone **M5** (stems): `M5.md`.

**Session 15 (2026-12-09/10):** merged M5-05, 07, 08a/b/c, 11, 12, 15, 16 (all reviewed; owner approved the M5-07 API, SPEC-CLI-023, retry entry). Batch checks m5b2, m5b3 green; m5b4/m5b5 red on the control cancel test (fake separator: whole-song copy, then `vec![v; n]` memcpy of 212 MB per stem; both fixed on main) + engine neutral flake. Owner: merge on a `merge` verdict without asking.

| # | Item | Where | Next step |
|---|---|---|---|
| 1 | Batch check `m5b6` (main after the fake fixes) | vps | **green** 2026-12-10 (exit 0) |
| 2 | M5-17 load-proof engine `neutral_stems_play_the_song` (Opus) | `agent/m5-17-neutral-stems-loadproof` (worktree `agent-a704617d32074645a`) | paused at 4c606a1 (WIP diagnostics). Resume: revert the 3 temporary DIAG changes of 4c606a1 (live_with prints, `diag_m5_17_race` test, `DIAG_LATE_DRIVER` in audio-out null.rs), then in `live_with` (render_vs_live.rs) call `clock.advance_and_settle(step, step)` before `pb.play()`; 5 load + 5 idle runs (3 load used); remove the M5-17 block in `.config/nextest.toml`. Test-only, no rt review |
| 3 | M5-08 part 4: control mixer model/actions + `play` mixer (Sonnet) | `agent/m5-08d-play-mixer` (worktree `agent-a7912568dd00cbc60`) | paused at 058d386, clean; ACs 1–4 + control pack done (control 106 + cli `play::` 78 tests pass). Resume: `cargo xtask check --changed` (clippy fixes since last run unverified), then one Sonnet review; spec line for SPEC-CLI-012 needs owner OK |
| 4 | Owner decisions pending | — | (a) SPEC-CLI-023 addition: "`lento stems models` lists the built-in models (id, MB, licence, downloaded). `lento stems download [MODEL]` (default htdemucs) fetches, checks SHA-256, prints the path; Ctrl-C exits 130, no partial file; present → no download; unknown id → exit 2. `stems split` never downloads by itself." (b) SPEC-CLI-012 mixer keys line (row notes). Recommendation: add both |
| 5 | Queue | — | M5-09 GUI (after M5-08d; uses its control mixer model; includes M5-10 = GUI sends `trainer_ui::chime()`), then M5 AC audit (`M5-ac-audit.md`), flake runs, exit test |

Row notes: M5-17 cause (inferred, not reproduced): `live_with` starts play before the null driver thread has handled t = 0; a starved driver shifts one capture by a buffer → lag ≠ 0. Probably test-only. M5-08d keys: `f` toggles mixer mode; inside: Left/Right select, Up/Down ±1 dB, `m` mute, `s` solo, `0` reset, `1`–`9` presets, Esc/`f` leave. Proposed SPEC-CLI-012 line: "With cached stems, `f` turns the stem mixer on or off. While it is on: Left/Right select a stem, Up/Down change its gain by 1 dB (-60 dB is off), `m` mutes, `s` solos, `0` resets, `1`-`9` apply a stem preset; the mix is saved in the session."

Follow-ups (M5.md): M5-11 44.1 kHz only (share render's resampler), cancel ≤ ~0.7 s, htdemucs_ft RAM check, 97 s CPU/audio-min on vps; CLI: session-mix base for `render --stems` untested, `stems list` probes known models only, Ctrl-C paths untested.

Lessons: worktree-isolated agents may leave work on `worktree-agent-<id>`: name `agent/<issue>` in the prompt (works) and check `git worktree list` before merging; merge, verify, then clean up in a separate command (never `branch -D` with the merge). Never chain `git merge && … ; git commit -a`. Test fakes that allocate per stem: `vec![v; n]` clones (real memcpy) — use `(0..n).map(|_| vec![..])`.
Lessons session 14: vps jobs build from one fixed dir (`~/work`); sccache restarted per job; no backticks in the `scripts/vps` heredoc; `cargo test` needs `--no-fail-fast`. `scripts/housekeep.sh` is a dry run without `--yes`.

**Known flakes** (retried once by nextest, `.config/nextest.toml`): `export_playback` no-xrun (vps);
render `progress_comes_at_least_once_a_second`; `snapshot_light` lavapipe crash; control `playhead_live`;
engine `stems_tests::neutral_stems_play_the_song` (owner OK 2026-12-10; M5-17 may remove it).

**Session end checklist:** this table current · `main` pushed · worktrees: main + the 2 paused ·
vps runs listed in `scripts/vps status` · battery checked.
