#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Merge an agent branch into master with the routine conflict handling.
# Usage: scripts/merge-issue.sh [--no-check] <branch>
set -euo pipefail

check=1
branch=""
for a in "$@"; do
    case "$a" in
    --no-check) check=0 ;;
    -*) echo "unknown flag: $a" >&2; exit 2 ;;
    *) branch="$a" ;;
    esac
done
[ -n "$branch" ] || { echo "usage: $0 [--no-check] <branch>" >&2; exit 2; }

cd "$(git rev-parse --show-toplevel)"
[ "$(git branch --show-current)" = master ] || { echo "not on master" >&2; exit 1; }
[ -z "$(git status --porcelain)" ] || { echo "working tree is not clean" >&2; exit 1; }

note=""
if ! git merge --no-ff --no-edit "$branch" >/dev/null 2>&1; then
    conflicts=$(git diff --name-only --diff-filter=U)
    if grep -q '^docs/milestones/.*\.md$' <<<"$conflicts"; then
        echo "STOP: milestone file conflict, resolve by hand (merge left in progress):" >&2
        echo "$conflicts" >&2
        exit 1
    fi
    if [ "$conflicts" != "Cargo.lock" ]; then
        git merge --abort
        echo "conflicts in:" >&2
        echo "$conflicts" >&2
        exit 1
    fi
    git checkout --ours Cargo.lock
    cargo update -w -q
    git add Cargo.lock
    git commit --no-edit -q
    note=" (Cargo.lock regenerated)"
fi

result="no check"
if [ "$check" = 1 ]; then
    if cargo xtask check --changed --base HEAD~1; then
        result="check ok"
    else
        echo "merged $branch$note, but check FAILED" >&2
        exit 1
    fi
fi
echo "merged $branch into master at $(git rev-parse --short HEAD)$note: $result"
