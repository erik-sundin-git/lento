# ADR 0009: Release tooling (tarballs, source, SBOM, release workflow)

- Status: proposed (owner D4, 2026-12-13: `dist` + `cargo-cyclonedx`, versioning by `cargo xtask release`)
- Date: 2026-12-17

## Context

M6 needs a repeatable release: CLI/GUI binaries, checksums, the GPL Corresponding Source and an
SBOM on every GitHub release (`docs/research/t5-a2-packaging.md` §3). The owner approved `dist`
(formerly cargo-dist) and `cargo-cyclonedx` (D4). Since then a closer look shows that
`cargo xtask dist` (M1) already does the hard part of `dist`'s job for this project:
- it builds `lento` and `lento-gui` with Rubber Band linked statically, copies the two native
  libraries that cannot be linked statically (fftw3, libsamplerate) beside the binaries and
  `patchelf`s the loader and rpath so no Nix store path stays referenced;
- it writes the Corresponding Source tarball (tracked files at HEAD plus `cargo vendor`).

`dist` targets plain `cargo build` on stock runners. Making it reproduce the static Rubber Band and
patchelf steps means custom build hooks in its generated workflow, which `dist` regenerates.

## Decision

1. **Keep `cargo xtask dist`** for the binary and source tarballs; **do not adopt `dist`**
   (deviation from D4, for the owner to confirm). Add to it: `SHA256SUMS` over every asset, and the
   SBOM (point 2). macOS/Windows installers (M8+) revisit `dist` then.
2. **`cargo-cyclonedx`** (Apache-2.0) writes `lento-<v>.cdx.json` for the workspace (CycloneDX
   1.5, `--all-features` so optional encoders are listed). It is a dev tool from nixpkgs in the
   flake dev shell, never a dependency of the program.
3. **`cargo xtask release <version>`** (no release-please; the changelog is curated per
   milestone): checks the tree is clean and on `main`, that `CHANGELOG.md` has a `## <version>`
   heading and the metainfo a matching `<release>` (xtask test from M6-03), bumps
   `workspace.package.version` and the flake package version, commits, and prints the `git tag`
   command. Tagging stays a manual step (release tags need the owner, CLAUDE.md).
4. **Release workflow** `.github/workflows/release.yml` on `v*` tags: `nix develop -c cargo xtask
   dist` on `ubuntu-22.04` x86_64 (glibc 2.35 baseline), then `gh release create` with the
   tarballs, `SHA256SUMS`, the SBOM and the CHANGELOG section as notes; `actions/attest-build-provenance`
   for the binary tarball. aarch64 is not built for 1.0.

## Consequences

- No new Rust dependency; one new dev tool (`cargo-cyclonedx`) and one new workflow file (CI: owner).
- The release path is the same command locally and in CI, so a failed CI release can be rerun by hand.
- Without `dist` there is no shell installer script; install docs point to the tarball, Flathub,
  Nix and the AUR.

## Evidence

`xtask/src/main.rs` `fn dist` (static Rubber Band, patchelf, vendored source tarball), used for
`v0.1.0`. `docs/research/t5-a2-packaging.md` §3.
