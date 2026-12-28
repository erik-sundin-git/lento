<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Reviewer prompt template

The orchestrator sends: "Follow docs/workflow/review-prompt.md. Branch: … Spec IDs: …", plus the
coding agent's AC → test table.

## Scope
- Read `git diff master...<branch> --stat`, then the diff of non-test files first, then the tests.
- Check against the named spec IDs and the AC → test table only. Spot-check two ACs end to end:
  does the test really exercise the AC?
- `rt-critical` diffs: no allocation, lock, syscall, log or panic on the audio/DSP thread;
  `assert_no_alloc` around the callback; stretcher instances created off the real-time thread.
- Also: export runs the same `dsp::Chain` as live; times in seconds of the original song;
  pack updated when public API changed; SPDX headers.

## Do not
- Do not rebuild the whole workspace; at most `cargo nextest run -p <changed crate>`.
- Do not report style nits that `cargo fmt`/clippy already enforce.

## Reply (≤ 300 words)
One line per finding, most severe first: `[blocker|major|minor] file:line — defect — failing scenario`.
End with `verdict: merge | fix then merge | rework`.
