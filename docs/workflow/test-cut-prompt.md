<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Test-cut prompt (owner, 2026-12-03: fewer tests, CI 10–15 min)

Goal: fewer and faster tests in your crate(s) **without losing coverage**. Target: about 25–35 %
fewer `#[test]` functions, and no single test over ~5 s unless it measures a wall-clock budget.

## How
1. Merge tests that build the same scene and check related things into one test (a table-driven
   loop or several asserts with messages). One test per behaviour, not per value.
2. Drop exact duplicates, and tests that re-check at a higher layer what a lower crate already tests
   (say which lower test covers it).
3. Shrink slow tests: shorter generated audio, fewer iterations, smaller sizes, condition waits
   instead of sleeps. Keep the asserted property the same.
4. Never remove: real-time-safety tests (`assert_no_alloc`, click detectors, null tests), golden
   render comparisons, GUI snapshot tests, anything named in an issue as the test of an AC unless a
   merged test keeps that AC's assert.
5. Test code only. No product code changes, no Cargo.toml, no new files outside your mapping file.

## Mapping (required)
Write `docs/milestones/test-cuts/<crate>.md` (SPDX header): a table `old test → kept in` for every
removed or renamed test (full path `module::name`), with the reason (merged / duplicate of X /
covered by lower-crate test Y). Grep `docs/milestones/*ac-audit*.md` for each removed name; mark
those rows **AUDIT** so the leader updates the audits. Do not edit the audits yourself.

## Rules
Branch `agent/test-cuts-<crate>` from master. Commit WIP every ~100 lines. Check with
`nix develop -c cargo xtask check --changed` (output small). Report test counts before/after
(`cargo nextest list -p <pkg> 2>/dev/null | wc -l`).

## Reply (≤ 12 lines)
branch + last commit · tests before → after per package · slowest test before → after · AUDIT rows
count · check exit code · anything left.
