<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# State (read first; ≤ 40 lines)

One row per open branch or run. The orchestrator edits a row on every state change, so a new
session (after a usage limit, a reboot or a break) resumes from this table alone. Milestone goals,
owner decisions and design notes: `M4.md`. Closed work: `M4-archive.md`.

_Updated 2026-12-05 (session 14)._ **M4 done: `v0.2.0` tagged 2026-12-05.** Next: M5 planning (owner).

**Session 14 (2026-12-05):** resumed at 26 % battery. **Session 13 (2026-12-03).** Goal: M4 exit-test fixes, then tag `v0.2.0`. CI warm ≈ 10.5 min. Leader agent with up to 4 Sonnet + 1 Opus agents (owner, 2026-12-03).

| # | Item | Where | Next step |
|---|---|---|---|
| 1 | Exit-test fixes M4-28, 29, 30 merged (all 7 items, `M4-exit-test.md`); snapshots re-recorded on the host | main | `settings_light.png` checked: only timing state differs (old vps frame caught pos 0:00.194 + a status message; new = clean 0:00.000), fine. `exit1` died at setup (vps devshell lacked `scripts/` for `lento-watch`; fixed in `scripts/vps`); `exit2`: all builds/tests ok, name grep hit `.direnv` (now skipped + not synced); `exit3` green. CI run 47532411075 red: dsp `beats_keep_time_across_the_gap` + `beat_and_pass_length_hold_across_the_wrap` ~7 ms off (±2 ms = LOOP-032 AC3), runner-CPU dependent (host passes); run 47533050118 green (same code). Owner 2026-12-05: tag after `flake3`, dsp timing → M5. `flake3` (5 idle + 5 load + 3 dsp) running on the vps |
| 2 | Tag | — | `git tag -a v0.2.0 -m "Lento 0.2.0 (M4)"` + push (owner approved), only after 1 is green |
| 3 | M5 backlog | — | trainer chime (engine cue); dsp beat timing on some CI CPUs (owner 2026-12-05, `M4.md`); `playhead_live` on the retry list? (owner) |

Lessons this session: vps jobs must build from one fixed dir (`~/work`, done in `scripts/vps`); the sccache server is restarted per job; never put backticks in the `scripts/vps` job heredoc; `cargo test` without `--no-fail-fast` stops at the first failing binary (bad timings).

**After the batch check is green:** push `main`; 20× idle + load flake runs (`dsp`, `engine`,
`render`, `control`); drawer frame-time probe (`apps/gui/tests/timings.rs`, `#[ignore]`); owner's
exit test; tag `v0.2.0`.

**Known flakes** (rerun, don't fix; retried once by nextest, `.config/nextest.toml`):
`export_playback` no-xrun on the vps; `render background::progress_comes_at_least_once_a_second`;
`snapshot_light` lavapipe crash (once).

**Session end checklist:** this table current · `main` pushed · `scripts/housekeep.sh` run ·
vps runs listed in `scripts/vps status` · battery checked.
