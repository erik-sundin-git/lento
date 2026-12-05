<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# State (read first; ≤ 40 lines)

One row per open branch or run. The orchestrator edits a row on every state change, so a new
session (after a usage limit, a reboot or a break) resumes from this table alone. Milestone goals,
owner decisions and design notes: `M4.md`. Closed work: `M4-archive.md`.

_Updated 2026-12-05 (session 14)._ M4 done (`v0.2.0` tagged). Milestone **M5** (stems): plan and issues in `M5.md`.

**Session 14 (2026-12-05):** exit3 full check green, flake3 green, CI green; `v0.2.0` tagged and pushed. Tooling fixes: `scripts/vps` copies `scripts/` into the devshell; `.direnv` skipped by the name grep and the vps sync. CI warm ≈ 10.5–15 min. Leader agent with up to 4 Sonnet + 1 Opus agents (owner, 2026-12-03).

| # | Item | Where | Next step |
|---|---|---|---|
| 1 | M5-01 dsp beat timing (Opus, report + fix proposal) | `agent/m5-01-dsp-beat-timing` | agent running |
| 2 | M5-03 ONNX spike (Sonnet) → ADR 0008 draft | `agent/m5-03-stems-onnx-spike` | agent running |
| 3 | M5-04 `crates/stems` (Sonnet) | `agent/m5-04-stems-crate` | agent running |
| 4 | M5-06 session stem mix + presets (Sonnet) | `agent/m5-06-session-stem-mix` | agent running |
| 5 | Queue | — | M5-05 dsp mixer (Opus) after M5-01 frees the Opus slot; then M5-07 engine; ADR 0008 after M5-03 |

Lessons this session: vps jobs must build from one fixed dir (`~/work`, done in `scripts/vps`); the sccache server is restarted per job; never put backticks in the `scripts/vps` job heredoc; `cargo test` without `--no-fail-fast` stops at the first failing binary (bad timings).

**Next session:** start from the table; M4 issues go to `M4-archive.md` when M5 starts.

**Known flakes** (rerun, don't fix; retried once by nextest, `.config/nextest.toml`):
`export_playback` no-xrun on the vps; `render background::progress_comes_at_least_once_a_second`;
`snapshot_light` lavapipe crash (once).

**Session end checklist:** this table current · `main` pushed · `scripts/housekeep.sh` run ·
vps runs listed in `scripts/vps status` · battery checked.
