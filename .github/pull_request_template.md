## Summary
<!-- What and why. -->

Closes #

## Test evidence
<!-- Commands run and results. `cargo xtask check` must pass. -->

## Checklist
- [ ] **Clean room:** I worked only from `docs/spec/`, public docs and `docs/research/`. I did not use the original's binaries or decompile them, and I copied none of its art or text.
- [ ] **Real-time safety:** no allocation, locks, syscalls, logging or panics in the audio callback or DSP thread (or not applicable).
- [ ] Tests for the acceptance criteria were written first and pass.
- [ ] No new dependency, or an ADR in `docs/adr/` was added and approved.
- [ ] Docs and CHANGELOG are updated where behaviour changed.
