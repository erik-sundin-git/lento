#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Host cleanup. Dry run by default; --yes acts.
set -u
YES=0
[ "${1:-}" = --yes ] && YES=1
act() { if [ $YES = 1 ]; then "$@"; fi; }
here=$(git rev-parse --show-toplevel)
main_wt=$(git worktree list --porcelain | awk '/^worktree /{print $2; exit}')
merged=$(git branch --merged master --format='%(refname:short)')
echo "== worktrees ($([ $YES = 1 ] && echo ACTING || echo dry run))"

check() {
  local wt=$1 br=$2 why=
  [ -n "$wt" ] || return 0
  if [ "$wt" = "$main_wt" ] || [ "$wt" = "$here" ]; then return 0; fi
  # A detached HEAD may hold commits on no branch: never remove it automatically.
  if [ -z "$br" ]; then echo "skip $wt (detached HEAD)"; return 0
  elif ! git show-ref -q --verify "refs/heads/$br"; then why="branch gone"
  elif [ "$br" != master ] && grep -qxF "$br" <<<"$merged"; then why="merged"
  else return 0; fi
  if [ ! -d "$wt" ]; then echo "skip $wt (missing dir, run git worktree prune)"; return 0; fi
  if [ -n "$(git -C "$wt" status --porcelain 2>/dev/null)" ]; then echo "skip $wt (uncommitted)"; return 0; fi
  if [ -n "$(find "$wt" -path '*/.git' -prune -o -type f -mmin -60 -print -quit)" ]; then
    echo "skip $wt (modified < 1 h)"; return 0
  fi
  echo "$(du -sh "$wt" | cut -f1)  $wt  [${br:-none}: $why]"
  act git worktree remove -f -f "$wt"
  if [ -n "$br" ] && git show-ref -q --verify "refs/heads/$br"; then act git branch -d "$br"; fi
}

wt=; br=
while read -r k v; do
  case $k in
  worktree) wt=$v; br= ;;
  branch) br=${v#refs/heads/} ;;
  "") check "$wt" "$br"; wt=; br= ;;
  esac
done < <(git worktree list --porcelain; echo)

echo "== merged branches without a worktree (agent leftovers)"
for b in $(git branch --merged master --format='%(refname:short)' | grep -E '^(worktree-agent-|agent/)'); do
  git worktree list --porcelain | grep -qxF "branch refs/heads/$b" && continue
  echo "branch $b"; act git branch -d "$b"
done

echo "== /tmp"
find /tmp -maxdepth 1 -name 'check-*' -mtime +1 -print | while read -r d; do
  echo "$(du -sh "$d" | cut -f1)  $d"; act rm -rf "$d"
done
# shellcheck disable=SC2012
ls -dt /tmp/claude-1000/*/ 2>/dev/null | tail -n +4 | while read -r d; do
  [ -n "$(find "${d%/}" -maxdepth 0 -mtime +7)" ] || continue
  echo "$(du -sh "$d" | cut -f1)  $d"; act rm -rf "$d"
done
df -h ~
