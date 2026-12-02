<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# scripts

## `scripts/vps` (detached runs on the vps; one run at a time via `~/vps.lock`)
- `vps check <worktree> <tag>`: `cargo xtask check`.
- `vps snap <worktree> <tag> [filter]`: record GUI snapshots (`UPDATE_SNAPSHOTS=1`), list changed PNGs.
- `vps run <worktree> <tag> -- <cmd...>`: any command in the dev shell.
- `vps status [tag]`, `vps log <tag> [n]`, `vps wait <tag>` (polls every 20 s, prints the filtered log tail).
- `vps fetch <tag> <worktree>`: copy snapshots back, print the changed list.

Start returns at once; the job survives a lost ssh session. State lives in
`~/runs/<tag>/{log,status,exit,changed}` on the vps. A busy lock queues the job (up to 2 h) and
prints "queued behind: <tag>". Rsync excludes are in `scripts/vps.exclude`. Before each start the
vps frees disk if under 10 GB and refuses under 6 GB. Test overrides: `VPS_SSH`, `VPS_HOST`.

## `scripts/housekeep.sh [--yes]` (host; dry run by default)
Removes worktrees and branches that are merged into main or whose branch is gone, except dirty
ones, ones modified in the last hour and the current one. Also deletes `/tmp/check-*` older than
1 day and `/tmp/claude-1000/*/` older than 7 days (newest 3 kept). Ends with `df -h ~`.

## Merging and scoped checks
- `scripts/merge-issue.sh [--no-check] <branch>`: on a clean `main`, `git merge --no-ff <branch>`.
  Cargo.lock-only conflicts are resolved (main's file, then `cargo update -w`); milestone-file
  conflicts stop for a human; any other conflict aborts the merge and lists the files. Then runs
  `cargo xtask check --changed --base HEAD~1` unless `--no-check`. Never pushes.
- `cargo xtask check --changed [--base <rev>] [--dry-run]`: check only the packages the diff
  touches plus their reverse dependents (default base: `git merge-base HEAD main`).
  Root files (Cargo.*, flake.*, .config/, xtask/) fall back to the full check; docs-only diffs
  run fmt and the name grep. `--dry-run` prints the plan and runs nothing.
