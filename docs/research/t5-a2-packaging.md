# T5-A2: Build, Packaging, Distribution & Release Engineering

Assumptions: Rust workspace (`core` engine crate, `cli` binary, `gui` binary), Rubber Band for time-stretch/pitch-shift, project licence GPL-3.0-or-later (Rubber Band is GPL-2.0-or-later, so this works). Notes for C++/Qt are at the end.

## 1. Linux channels

| Channel | Role | Notes |
|---|---|---|
| **Flathub** | **Primary for the GUI** | Sandboxed, works on every distro, updates itself, reaches the most desktop users. |
| **GitHub Release tarballs (via `dist`)** | **Primary for the CLI** | Prebuilt x86_64 and aarch64 binaries, plus a shell installer script. |
| `cargo install <cli-crate>` | Secondary CLI | Needs a C++ compiler for the vendored Rubber Band; document that. |
| AUR (`-bin`, `-git`) | Community-maintained | We ship a reference PKGBUILD in `packaging/`. |
| Nix | `flake.nix` in the repo | Used for dev shells too; push to nixpkgs once stable (nixpkgs already has `rubberband`). |
| .deb / .rpm | Later / downstream | `cargo-deb` / `cargo-generate-rpm` on releases is cheap. The real goal is official Debian/Fedora packages, which need system-library builds (see §2). |
| AppImage | Optional, low priority | Bundling audio libraries is fragile (libasound/libpipewire must come from the host). Ship it only if users ask. |

**Flatpak specifics**
- **Audio:** `--socket=pulseaudio`. This is the Flathub-approved route; it goes through pipewire-pulse on modern systems. PipeWire has no stable portal-mediated native socket for playback yet. Use `cpal` (or the audio layer Team 2 picks) with its PulseAudio/ALSA backend inside the sandbox. Revisit native `--socket=pipewire` only if latency measurements require it.
- **Files:** use the FileChooser portal (`rfd` with its `xdg-portal` backend, or `ashpd`), with no blanket `--filesystem=home`. Drag-and-drop works through the document portal. An optional `--filesystem=xdg-music:ro` is justifiable for a "recent files / library" feature. Persist recent files as portal document paths, or re-request access.
- **Codecs:** recent `org.freedesktop.Platform` runtimes (24.08+) ship a restricted FFmpeg, and patent-encumbered codecs come through the auto-installed `org.freedesktop.Platform.codecs-extra` extension. If we use Symphonia as the default decoder (recommended, §2), we need **no FFmpeg extension at all** for audio files. If we add FFmpeg for video files or rare formats, link against the runtime's libavcodec, or declare `org.freedesktop.Platform.ffmpeg-full` via `add-extensions`. Never bundle our own patented encoders.
- **Offline build:** Flathub builds without network access. Generate `cargo-sources.json` with `flatpak-cargo-generator.py` from `Cargo.lock`, and regenerate it in CI on every lockfile change.
- **Required metadata:** AppStream metainfo with `<releases>` generated from the changelog, `<content_rating>`, screenshots, and a .desktop file with MIME types (audio/*, video/*). App ID `io.github.<org>.<Name>`. Avoid any Roni Music trademark in the ID or name (coordinate with the legal agent).
- **CLI inside Flatpak:** works as `flatpak run --command=<cli> <id>`, but that is awkward. This is another reason the CLI's primary channel is native binaries.

## 2. Dependency strategy

**Decoding: Symphonia by default, FFmpeg optional.** Symphonia is pure Rust under MPL-2.0 (GPL-compatible) and covers MP3, AAC/M4A, ALAC, FLAC, Vorbis/Ogg, WAV/AIFF and PCM. This removes FFmpeg from the default build and packaging story. Put FFmpeg behind a cargo feature (`ffmpeg`, via `ffmpeg-next`, always **dynamically linked** to system or runtime libav*). Use it for video soundtracks (MP4/MKV/WebM), Opus-in-MKV, WMA, etc. Distro and Flatpak builds can enable it; the `cargo install` default leaves it off.

**Rubber Band: vendor + static by default, system optional.**
- Default: a `-sys` crate that compiles Rubber Band's single-compilation-unit source (`single/RubberBandSingle.cpp`) through the `cc` crate, with the built-in FFT and resampler. That gives no FFTW or libsamplerate runtime dependencies, and it builds identically on Linux, macOS and Windows (MSVC). Static linking is fine because the whole project is GPL.
- Feature `system-rubberband`: link librubberband (v3.x) through pkg-config. Debian and Fedora policy forbids vendored copies, so this is required for official distro packaging and also suits Nix.
- Do the same for any other C/C++ dependency: vendored by default, system via feature.

**GPL compliance in bundles**
- Release binaries and Flatpaks are GPL object code, so we must provide the Corresponding Source. Attach a `*-src.tar.gz` that includes `cargo vendor` output (all Rust and C++ sources, including the Rubber Band copy) to every GitHub release. The Flatpak manifest pins source URLs and hashes, which satisfies this for Flathub.
- Generate the third-party licence notice with `cargo-about` (or `cargo-bundle-licenses`). Ship it in every artifact and show it in the About dialog, together with the Rubber Band and Symphonia credits.
- Enforce licence policy with `cargo-deny`: allow-list GPL-compatible licences (MIT, Apache-2.0, BSD, MPL-2.0, Zlib, ISC, LGPL, GPL-2.0+/3.0) and deny GPL-2.0-only crates if we choose GPLv3, plus anything proprietary or unknown.
- Commercial Rubber Band licences exist. They are irrelevant to us, but our own code must stay GPL so we never need one.

**Patents and codecs.** MP3 patents have expired worldwide (2017), so MP3 decoding, and MP3 export through LAME if we want it, are fine. AAC decoding is the residual grey area. Symphonia's AAC decoder is the same kind of exposure every Linux distro already accepts. Fedora is the strictest case, so a Fedora package may need to build without AAC (make AAC a cargo feature). **Exporting:** offer WAV, FLAC, Ogg Vorbis and Opus (all royalty-free), plus MP3 via LAME as optional. **Do not ship an AAC or H.264 encoder.** When FFmpeg is enabled, use only what the host or runtime FFmpeg provides.

## 3. CI/CD

**GitHub Actions matrix (from day 1):**
- `ubuntu-22.04` x86_64. Its glibc 2.35 is the baseline for release binaries.
- `ubuntu-24.04-arm` aarch64 (native arm runners).
- `fedora:latest` container, building with `system-rubberband` and FFmpeg enabled to catch distro breakage.
- `macos-14` (arm64) and `windows-latest` (MSVC): **build and test only, no release**. This keeps Linux-isms out of the codebase at almost no cost.
- Jobs: `fmt`, `clippy -D warnings`, `test` (including Team 5 golden-audio regression tests run headless with a null audio sink), `cargo-deny`, MSRV check, `flatpak-builder` via `flatpak/flatpak-github-actions` on PRs that touch `packaging/` or `Cargo.lock`, and a docs/AppStream lint (`appstreamcli validate`, `desktop-file-validate`).
- Cache with `Swatinem/rust-cache` and sccache, which matters for C++ compile time.

**Reproducible builds:** commit `Cargo.lock` and `rust-toolchain.toml` (pinned stable). Build with `--locked`, `SOURCE_DATE_EPOCH` from the tag commit, `--remap-path-prefix`, and `CARGO_PROFILE_RELEASE_*` settings (`lto="thin"`, `codegen-units=1`, `strip` with separate debuginfo kept as a release asset). A weekly job rebuilds the last tag and diffs the hashes. Publish an SBOM (`cargo-cyclonedx`) and GitHub artifact attestations (`actions/attest-build-provenance`) for supply-chain verification.

**Release automation:**
- **release-please** for versioning. It reads Conventional Commits and opens a release PR that bumps the version and writes `CHANGELOG.md`. Merging that PR creates the tag.
- **`dist` (formerly cargo-dist)** runs on the tag. It builds the CLI and GUI tarballs for each target, a shell installer, checksums, and (later) an MSI, a Homebrew tap and a PowerShell installer, then uploads them to the GitHub Release. A custom job adds the source tarball, the SBOM and the .deb/.rpm files.
- A follow-up job opens a PR against the Flathub repo (`flathub/<app-id>`) that bumps the tag, commit and `cargo-sources.json`, using the Flathub external-data checker or our own script. It also regenerates the AppStream `<releases>` entries.
- **Versioning:** one lockstep SemVer for the workspace. Stay on 0.x until the CLI flags and the project/marker file format are frozen. After that, a breaking change to the CLI or project format means a major bump. Publish `core` to crates.io only if we commit to its API; otherwise mark it `publish = false` and publish just the CLI.

**Update notification:** none built in by default, because Flatpak, distros, Nix and AUR handle updates. A compile-time feature `update-check` (off in Flatpak and distro builds) gives standalone tarball, macOS and Windows builds a **opt-in** "check for updates" that makes one GET to the GitHub Releases API. It is never automatic on first launch and sends no identifiers.

## 4. macOS and Windows (later): decisions to make now

- **Abstractions:** use `cpal` (CoreAudio/WASAPI) and `directories` for config, cache and state paths. Use `rfd` for file dialogs (native on all three platforms). No PipeWire-specific APIs in `core`.
- **Build:** the vendored Rubber Band through `cc` already builds with clang and MSVC. Avoid FFTW, autotools-only dependencies and pkg-config-only discovery on the default path. Keep FFmpeg optional, because shipping it on macOS/Windows means bundling LGPL/GPL dylibs or DLLs plus their source.
- **macOS:** an Apple Developer ID ($99/year), hardened runtime, `notarytool` notarisation and stapling, a `.app` built with `cargo-packager` or `cargo-bundle`, and a signed DMG. Prefer a universal2 binary, or separate arm64 and x86_64 builds. Distribute directly and through a Homebrew cask. **No Mac App Store:** its terms conflict with the GPL (the VLC precedent).
- **Windows:** Authenticode signing through **SignPath Foundation** (free for OSS) or Azure Trusted Signing (cheap). Ship an MSI from `dist`/WiX or an Inno Setup installer first, then winget and Scoop manifests. MSIX or the Microsoft Store can come later and is optional. Store GPL compatibility needs a legal check before we pursue it.
- Keep signing secrets in GitHub Environments with required reviewers, and run signing only on tag builds.

## 5. Crash reporting and telemetry

**Recommendation: no telemetry, ever. No automatic crash upload.**
- Install a panic hook (`human-panic`-style) that writes a local report to `$XDG_STATE_HOME/<app>/crashes/`, or the platform equivalent. The report holds the version, OS, audio backend, a backtrace and the last N log lines, with **no file paths or names** unless the user agrees to include them.
- On the next launch the GUI offers "Copy report" and "Open GitHub issue" (a pre-filled URL, sent from the user's browser). The CLI prints the report path.
- Add `--verbose` / `RUST_LOG` logging and a `diagnose` CLI subcommand that dumps the audio devices, decoder features and build features (vendored vs. system Rubber Band, FFmpeg on or off).
- If maintainers later want aggregate crash data, the only acceptable form is **opt-in, off by default**, sent to a self-hosted endpoint (e.g. GlitchTip) and disclosed in the AppStream metainfo. Flathub reviewers and privacy-minded musicians both reward "no network at all".

## 6. If the stack is C++ instead

Use CMake presets and vcpkg or system packages. Qt 6 (LGPL/GPL) uses the Flathub `org.kde.Platform` runtime. JUCE 8 is AGPLv3/commercial; AGPLv3 can be combined with GPLv3 but adds obligations, so check this with the legal agent. CPack produces .deb/.rpm, and CI and Flatpak work the same way. Replace release-please's Rust plugin with its `simple` strategy, and replace `dist` with custom matrix jobs plus `macdeployqt`/`windeployqt`. Everything else in this draft still applies.

## Summary of recommendations
1. GUI goes to Flathub; the CLI ships as `dist`-built GitHub binaries plus `cargo install`. Nix flake and AUR in-repo; .deb/.rpm and distro packages later.
2. Symphonia as the default decoder, FFmpeg as an optional dynamically linked feature. Rubber Band vendored and static by default, with a `system-rubberband` feature for distros.
3. No AAC or H.264 encoders. Export WAV, FLAC, Vorbis, Opus and MP3 (LAME).
4. GPL compliance: a source tarball with vendored dependencies, `cargo-about` notices and `cargo-deny` policy on every release.
5. GitHub Actions on all three OSes from day 1 (macOS/Windows build-only). release-please plus `dist`. Reproducible, pinned toolchain, SBOM and attestations.
6. No telemetry. Local crash reports with a user-initiated "open issue". Opt-in update check only on self-updating builds.
