<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# State (read first; ≤ 40 lines)

One row per open branch or run. The orchestrator edits a row on every state change, so a new
session (after a usage limit, a reboot or a break) resumes from this table alone. Milestone goals,
owner decisions and design notes: `M4.md`. Closed work: `M4-archive.md`.

_Updated 2026-12-02 (session 12)._ Milestone **M4** (exit test, then tag `v0.2.0`, pre-approved).

| Item | Branch / worktree | Status | Next step |
|---|---|---|---|
| M4-25, 26, 27 | merged to main | snapshot re-record + full check of the batch on the vps | commit changed PNGs; read `exit N` |
| test-speed | merged to main | mold, nextest, sccache, dev profile, CI disk fix | confirm CI green on GitHub after push |
| vps tools | `agent/vps-tools` | agent (Sonnet) writing `scripts/vps`, `scripts/housekeep.sh` | review, merge, replace /tmp helpers |
| pack summaries | `agent/pack-summaries` | agent (Sonnet), docs only | check diff, merge |
| workflow plan | main | `docs/workflow/plan.md` | do phases 1–2 in order |

**After the batch check is green:** push `main`; 20× idle + load flake runs (`dsp`, `engine`,
`render`, `control`); drawer frame-time probe (`apps/gui/tests/timings.rs`, `#[ignore]`); owner's
exit test; tag `v0.2.0`.

**Known flakes** (rerun, don't fix; retried once by nextest, `.config/nextest.toml`):
`export_playback` no-xrun on the vps; `render background::progress_comes_at_least_once_a_second`;
`snapshot_light` lavapipe crash (once).

**Session end checklist:** this table current · `main` pushed · `scripts/housekeep.sh` run ·
vps runs listed in `scripts/vps status` · battery checked.
