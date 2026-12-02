<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# State (read first; ≤ 40 lines)

One row per open branch or run. The orchestrator edits a row on every state change, so a new
session (after a usage limit, a reboot or a break) resumes from this table alone. Milestone goals,
owner decisions and design notes: `M4.md`. Closed work: `M4-archive.md`.

_Updated 2026-12-02 (session 12)._ Milestone **M4** (exit test, then tag `v0.2.0`, pre-approved).

| Item | Branch / worktree | Status | Next step |
|---|---|---|---|
| M4-25, 26, 27 | merged to main | vps snapshot re-record of the batch, then `scripts/vps check . batch1` (detached) | commit changed PNGs; `scripts/vps wait batch1` |
| test-speed, vps tools, packs, workflow docs, check --changed | merged to main | done | push main after batch1 is green; confirm CI |
| speed measurement | — | first numbers unreliable (cold 1691 s vs 303 s; nextest 327 s) | fair A/B via `scripts/vps run` (pre-test-speed `99708c5` vs main); then tune dep opt-level (likely 1 or audio crates only) |
| one test binary per crate | — | agent lost in a restart, no commits | restart after batch1; keep `engine/tests/shutdown.rs`, `render budget`, `analysis pyramid` separate |
| host snapshot determinism | — | not started | after batch1 |

**After the batch check is green:** push `main`; 20× idle + load flake runs (`dsp`, `engine`,
`render`, `control`); drawer frame-time probe (`apps/gui/tests/timings.rs`, `#[ignore]`); owner's
exit test; tag `v0.2.0`.

**Known flakes** (rerun, don't fix; retried once by nextest, `.config/nextest.toml`):
`export_playback` no-xrun on the vps; `render background::progress_comes_at_least_once_a_second`;
`snapshot_light` lavapipe crash (once).

**Session end checklist:** this table current · `main` pushed · `scripts/housekeep.sh` run ·
vps runs listed in `scripts/vps status` · battery checked.
