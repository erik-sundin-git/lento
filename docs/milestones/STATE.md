<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# State (read first; ≤ 40 lines)

One row per open branch or run. The orchestrator edits a row on every state change, so a new
session (after a usage limit, a reboot or a break) resumes from this table alone. Milestone goals,
owner decisions and design notes: `M4.md`. Closed work: `M4-archive.md`.

_Updated 2026-12-03 (session 13)._ Milestone **M4** (exit test, then tag `v0.2.0`, pre-approved).

**Session 13 (2026-12-03).** Goal: M4 exit-test fixes, then tag `v0.2.0`. CI warm ≈ 10.5 min. Leader agent with up to 4 Sonnet + 1 Opus agents (owner, 2026-12-03).

| # | Item | Where | Next step |
|---|---|---|---|
| 1 | M4-28 playlist buttons (exit #1–4) | Sonnet, `agent/m4-28-playlist-buttons` | review, merge |
| 2 | M4-29 EQ click goes through to the waveform (exit #5) | Sonnet, `agent/m4-29-click-through` | review, merge |
| 3 | M4-30 formants on by default + Ctrl+T trainer strip (exit #6, #7) | Sonnet, `agent/m4-30-formant-trainer-strip` | review, merge; read bench number |
| 4 | Then | — | re-record snapshots (host ok), one full check, CI green, tag + push `v0.2.0` (owner approved) |
| 5 | M5 backlog | — | trainer chime (engine cue), `playhead_live` retry-list question |

Lessons this session: vps jobs must build from one fixed dir (`~/work`, done in `scripts/vps`); the sccache server is restarted per job; never put backticks in the `scripts/vps` job heredoc; `cargo test` without `--no-fail-fast` stops at the first failing binary (bad timings).

**After the batch check is green:** push `main`; 20× idle + load flake runs (`dsp`, `engine`,
`render`, `control`); drawer frame-time probe (`apps/gui/tests/timings.rs`, `#[ignore]`); owner's
exit test; tag `v0.2.0`.

**Known flakes** (rerun, don't fix; retried once by nextest, `.config/nextest.toml`):
`export_playback` no-xrun on the vps; `render background::progress_comes_at_least_once_a_second`;
`snapshot_light` lavapipe crash (once).

**Session end checklist:** this table current · `main` pushed · `scripts/housekeep.sh` run ·
vps runs listed in `scripts/vps status` · battery checked.
