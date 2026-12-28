<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# scripts

## `scripts/vps` (detached runs on the vps; one run at a time via `~/vps.lock`)
- `vps check <worktree> <tag>`: `cargo xtask check`.
- `vps snap <worktree> <tag> [filter]`: record the Qt GUI goldens (Xvfb + lavapipe, `LENTO_QT_UPDATE_SNAPSHOTS=1`; filter = nextest args), list changed PNGs.
- `vps run <worktree> <tag> -- <cmd...>`: any command in the dev shell.
- `vps status [tag]`, `vps log <tag> [n]`, `vps wait <tag>` (polls every 20 s, prints the filtered log tail).
- `vps fetch <tag> <worktree>`: copy snapshots back, print the changed list.

Start returns at once; the job survives a lost ssh session. State lives in
`~/runs/<tag>/{log,status,exit,changed}` on the vps. A busy lock queues the job (up to 2 h) and
prints "queued behind: <tag>". Rsync excludes are in `scripts/vps.exclude`. Before each start the
vps frees disk if under 10 GB and refuses under 6 GB. Test overrides: `VPS_SSH`, `VPS_HOST`.

## `scripts/qt-dist.sh {build|smoke|all|clean}` (Qt release tarball, ADR 0012 amendment Q17)
- `build`: `cargo xtask dist-qt` in `ubuntu:22.04` against the aqtinstall Qt pinned in
  `packaging/qt/bundle.env`; `smoke`: `packaging/qt/smoke.sh` in a bare `debian:12`, then
  `packaging/qt/shot-check.py`. Results in `$WORK` (default `~/qt-dist`): `dist/`, `out/`.
- `RUNNER=docker|podman` (default when installed) or `RUNNER=bwrap` (the vps: no `newuidmap`, so
  Podman only exports the images and bubblewrap runs in them). Heavy (~2 GB download, cold
  build ~10 min): on the vps, `scripts/vps run <worktree> <tag> -- env RUNNER=bwrap scripts/qt-dist.sh all`.

## `scripts/housekeep.sh [--yes]` (host; dry run by default)
Removes worktrees and branches that are merged into master or whose branch is gone, except dirty
ones, ones modified in the last hour and the current one. Also deletes `/tmp/check-*` older than
1 day and `/tmp/claude-1000/*/` older than 7 days (newest 3 kept). Ends with `df -h ~`.

## Merging and scoped checks
- `scripts/merge-issue.sh [--no-check] <branch>`: on a clean `master`, `git merge --no-ff <branch>`.
  Cargo.lock-only conflicts are resolved (master's file, then `cargo update -w`); milestone-file
  conflicts stop for a human; any other conflict aborts the merge and lists the files. Then runs
  `cargo xtask check --changed --base HEAD~1` unless `--no-check`. Never pushes.
- `cargo xtask check --changed [--base <rev>] [--dry-run]`: check only the packages the diff
  touches plus their reverse dependents (default base: `git merge-base HEAD master`).
  Root files (Cargo.*, flake.*, .config/, xtask/) fall back to the full check; docs-only diffs
  run fmt and the name grep. `--dry-run` prints the plan and runs nothing.

## Build progress and `scripts/watch`
- `cargo xtask` writes one progress line per run to `$XDG_RUNTIME_DIR/lento-progress/<name>.txt` (fallback `/tmp/lento-progress-$USER/`); `<name>` is the worktree dir name or `LENTO_PROGRESS_NAME`. Format: `name | step | compiled N crates | tests done/total | failed F | mm:ss`; the last line of a `check` is `done: all green` or `done: FAILED <step>`.
- On the vps the same file lives in `~/runs/<tag>/lento-progress/`; `scripts/vps status` prints it under each running run.
- `lento-watch` (flake package; `scripts/watch` in the repo; `nix run .#watch`; on PATH in `nix develop`; `nix profile install .#lento-watch` for everywhere): a live, coloured terminal view of host runs (progress files touched in the last 15 min), vps runs (one ssh call) and GitHub CI (`gh`, `GH_REPO` preset), redrawn in place every 15 s (`lento-watch 5` for 5 s), until Ctrl+C: one section per source (host, vps, CI) with a status glyph, run time, current step and a progress bar for tests; only running and queued items by default (owner, 2026-12-18); `--all` adds finished items of the last 15–30 min, dimmed with their age, and one `stale` line for vps runs whose job process is gone (e.g. after a reboot); an unreachable vps or `gh` is one dim note. `--notify`: one `notify-send` every `WATCH_EVERY` s (default 300) plus one per finished item, stops after two idle rounds. `--once`: one round to stdout, plain and short (summary line, then `src state name time detail` rows, at most ~13 lines). `NO_COLOR=1` turns colour off. `scripts/vps status` prints `stale` for such dead runs too.
