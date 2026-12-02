<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# scripts

- `scripts/merge-issue.sh [--no-check] <branch>`: on a clean `main`, `git merge --no-ff <branch>`.
  Cargo.lock-only conflicts are resolved (main's file, then `cargo update -w`); milestone-file
  conflicts stop for a human; any other conflict aborts the merge and lists the files. Then runs
  `cargo xtask check --changed --base HEAD~1` unless `--no-check`. Never pushes.
- `cargo xtask check --changed [--base <rev>] [--dry-run]`: check only the packages the diff
  touches plus their reverse dependents (default base: `git merge-base HEAD main`).
  Root files (Cargo.*, flake.*, .config/, xtask/) fall back to the full check; docs-only diffs
  run fmt and the name grep. `--dry-run` prints the plan and runs nothing.
