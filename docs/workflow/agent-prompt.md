<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Coding-agent prompt template

The orchestrator fills the `<…>` slots and sends: "Follow docs/workflow/agent-prompt.md. Issue: …".
Agents read this file once; the orchestrator does not repeat it in prompts.

## Slots (the orchestrator fills these)
- **Issue:** `<M#-NN title>` and its text (ACs as a numbered list).
- **Branch:** `agent/<issue>-<slug>` from `master`.
- **Read:** `<spec IDs>`, `<ADR §>`, the `## Summary` of `docs/api/<crate>.md` for each crate you use.
- **Change:** `<exact files and functions, grepped by the orchestrator>`. Do not explore beyond them.
- **Do not touch:** `<files other running agents own (collision rule)>`.
- **Model tier / review tier:** `<Opus rt-critical | Sonnet | Haiku>`.

## Rules (always)
1. Tests first, one per AC, named after the behaviour. Then the code. About 400 changed lines at most.
2. Build and test only the crates you change: `cargo xtask check --changed` (fmt, clippy, nextest of
   changed crates and their dependents). The orchestrator runs the full check per merged batch.
3. **Commit work in progress** at least every ~100 changed lines (`wip: …` subject is fine; squash is
   not needed). Never end with uncommitted work: a usage limit or reboot must lose nothing.
4. GUI snapshots: do not re-record them. List the snapshot tests your change makes fail; the
   orchestrator re-records once per merged batch on the vps.
5. Public API changed → update `docs/api/<crate>.md` (Summary too) in the same branch.
6. SPDX header on every new file. Clean room and trademark rules of CLAUDE.md apply.
7. Keep tool output small (`-q`, `| tail`, `| grep`). Never paste build logs.
8. No new crates, native libraries, CI or CLAUDE.md edits.

## Reply (exactly this block, ≤ 15 lines)
```
branch: agent/…   last commit: <sha> <subject>
ACs: AC1 → <test name> | AC2 → <test> | …   (each AC mapped to its test)
checks: check --changed exit <N>; failing snapshots: <names or none>
left: <what is not done, or none>
resume: <one line: what the next agent does first>
```
