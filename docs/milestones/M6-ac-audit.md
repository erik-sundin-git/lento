<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# M6 AC audit and exit test (draft)

**Draft 2026-12-17, on `main` at `b6d2cb6`; M6-04b, the release run and M6-11 are still open.** Evidence: test names (`path::name`), files, or merge commits. Status: **met** (evidence found; merged and reviewed), **partly**, **open** (not done or not proven), **owner** (needs the owner's decision or hand check). Docs only; no product code changed. Test names were found by grep, not re-run here: the batch checks (`m6b4`..`m6b8`) are the run evidence.

## Audit

| Issue | AC / goal | Evidence | Status |
|---|---|---|---|
| M6-01 | 0.3.0 in Cargo.toml and flake; CHANGELOG 0.2.0 and 0.3.0 | `CHANGELOG.md`; xtask `tests::metainfo_lists_every_changelog_release` | met |
| M6-02 | M5 leftovers: Ctrl-C paths, `stems list` shows cached dirs, `mix_stems` cancel, session-mix base | merge `aa4234b`; `apps/cli/tests/cli/cli.rs::sigint_cancels_with_130_and_leaves_no_files`, `stems.rs::sigint_mid_split_exits_130_and_leaves_no_cache_entry`; `crates/render/src/stems.rs::mix_stems_cancellable` | met |
| M6-03 | metainfo, .desktop, icon, validators in `xtask check` | merge `5083116`; `packaging/linux/*.metainfo.xml`, `*.desktop`, `packaging/icons/lento.svg`; `xtask/src/main.rs` runs `desktop-file-validate` and `appstreamcli` (skipped if the tools are not in the shell) | met |
| M6-03 | Screenshots in the metainfo | `packaging/linux/screenshots/` holds only `README.txt`; `main.png` is not taken | **open** |
| M6-04 | Flatpak manifest, `cargo-sources.json`, `xtask flatpak-sources`, `--socket=pulseaudio`, network for model download only | merge `c8cbac9` (Opus review fixed); `packaging/flatpak/` | partly |
| M6-04 | Flatpak builds offline from manifest + `cargo-sources.json` (exit criterion) | a full `flatpak-builder` run is not proven (M6.md, M6-04 notes); vps run `m6-04b-fp` running | **open** |
| M6-04b | onnxruntime 1.27.1 built from source (Flathub wants no prebuilt binary); `lento stems list` works in the sandbox; aarch64 unverified | branch `agent/M6-04b-onnxruntime-src` (wip `052acd0`, not merged; vps `m6-04b-fp` attempt 1/4); Opus review pending | **open** |
| M6-05 | `xtask dist` tarballs + SHA256SUMS, source tarball (vendored crates incl. Rubber Band), SBOM, `xtask release`, `release.yml` on tags | merge `5509839`, ADR 0009; `xtask/src/main.rs` (`dist`, `release`), `.github/workflows/release.yml` | partly |
| M6-05 | First real `xtask dist` / `xtask release` run end to end | never run (M6.md follow-ups); first run at `1.0.0-rc1` or a test tag | **open** |
| M6-06 | AccessKit roles, names, values: waveform, playhead, loop handles, stem faders | merge `63e753e`; `apps/gui/tests/gui/a11y.rs::{waveform_is_a_named_slider_with_the_position_as_text, playhead_and_loop_handles_have_names_and_time_values, loop_handles_are_absent_without_a_loop, transport_buttons_have_names, stem_rows_have_named_faders_and_mute_solo_buttons}` | met (tree) |
| M6-06 | SPEC-GUI-031 "tested with Orca" | exit-test section 4 | **owner** |
| M6-07a | Fluent plumbing, `gui.language`, ADR 0010 | merge `23a8114`; `crates/config/tests/config/panels.rs::gui_language_defaults_to_auto_and_round_trips`; `crates/control/src/i18n.rs` | met |
| M6-07 | Every key exists in every locale | `crates/control/tests/control/i18n.rs::{every_english_id_exists_in_swedish_and_the_reverse, placeholders_match_per_message, ids_used_in_the_source_exist_in_english}` | met |
| M6-07b | GUI strings on Fluent (en + sv) | merge `5962859` | met |
| M6-07c | Key help, terminal player, labels/errors from other crates, export/loops save fallback | merge `b012282` | met |
| M6-07d | control messages, CLI status/progress, render `Update::Failed`, batch into a read-only folder | merge `3681458`; `apps/gui/src/export_panel.rs::a_batch_into_a_read_only_folder_reports_the_folder_once` | met |
| M6-07e | CLI `CliError` texts on Fluent | merge `a659422`; `apps/cli/tests/cli/render_flags.rs::usage_error_renders_in_swedish`; `cli-err-*` in `crates/control/i18n/` | met |
| M6-07 | Swedish wording | owner approved 2026-12-17 (M6.md); the `cli-err-*` block is still to check | **owner** |
| M6-07 | First-run hint (three steps, dismissible; SPEC-GUI-031 [v1]) | no code or ftl id found (grep `first_run`, `drag to loop`); M6-07c said "if built" | **owner** (build for 1.0 or DEFER to 1.1) |
| M6-07 | Leftovers: untranslated play-screen strings (`session saved`, `help`, `unbound`), `--loudness is ignored` warning | M6.md follow-ups (session 19) | partly |
| M6-08 | CLI flag inventory test; session v1 golden; unknown fields kept; spec marks frozen | merge `0e613fd`; `apps/cli/tests/cli/freeze.rs::cli_flags_match_frozen_v1_inventory`; `crates/session/tests/store.rs::{unknown_fields_round_trip, legacy_session_format_opens_and_resaves_as_lento}`; spec notes (owner OK) | met |
| M6-09a | User guide `docs/user/` (install, first song, loops, trainer, EQ, stems, export, keys, config) | merge `065c85d`; 10 pages | met |
| M6-09b | README for the public repo | merge `7898e28`; screenshot missing (see M6-03) | partly |
| M6-09c | CONTRIBUTING + CLA | merge `92f891f`; `docs/legal/CLA.md` 1.0 (owner approved); CLA bot skipped (owner) | met |
| M6-09d | `docs/dev/architecture.md` | merge `20c7982` | met |
| M6-09e | Man pages from clap in xtask, in the dist tarball | merge `1621c48`; `xtask man` (49 pages) | met |
| M6-10 | AUR `PKGBUILD` + `.SRCINFO`, release bumps them, `xtask aur-sums` | merge `d549eb6`; `packaging/aur/PKGBUILD` | partly |
| M6-10 | `makepkg`, `--printsrcinfo`, depends list proven on Arch | not run on Arch (first release) | **open** |
| M6-11 | Flathub submission PR after `v1.0.0-rc1` | needs rc1 and M6-04b | **open** |
| M6-12 | This audit + exit-test checklist | this file (draft) | partly |
| Exit | 1.0 on Flathub | M6-11 | **open** |
| Exit | Every M6 issue merged; `cargo xtask check` green on main (vps); CI green | last green `m6b6`; `m6b8` pending (after 07e); CI required checks `linux (lint\|test)` | partly |
| Exit | Releases carry tarballs, checksums, Corresponding Source, SBOM | `release.yml`, ADR 0009; unproven (first run) | **open** |
| Exit | Owner exit test on real hardware before `v1.0.0` | checklist below | **owner** |

**Counts (rows):** met 15, partly 7, open 8, owner 4. Open: screenshot, Flatpak offline build, M6-04b, first release run, AUR on Arch, M6-11, 1.0 on Flathub, release assets.

**Needs the owner:** (1) first-run hint: build or DEFER; (2) check the Swedish `cli-err-*`; (3) ADR 0010 wording `ui.language` -> `gui.language`; (4) if M6-04b fails 4 attempts: ship the Flatpak without built-in stems (D3 alternative) or keep the prebuilt binary and skip Flathub for now.

## Exit test for the owner (gate for `1.0.0-rc1`; `v1.0.0` after rc1 and Flathub)

Run on real hardware. Tick each line; write findings into `M6-exit-test.md` as change requests (as in `M4-exit-test.md`). Start after M6-04b is merged, the screenshot is in, and the final batch check is green.

**Pre-flight (leader)**
- [ ] `cargo xtask check` green on main (vps); CI green; `STATE.md` current.
- [ ] `packaging/linux/screenshots/main.png` taken (GUI with a song, loop, waveform) and referenced by the metainfo and the README; `appstreamcli validate` passes.
- [ ] `cargo xtask release 1.0.0-rc1` ran (first real run); the release has CLI/GUI tarballs, `SHA256SUMS`, source tarball and SBOM.

**1. Tarball install**
- [ ] Download the dist tarball from the rc1 release; `sha256sum -c SHA256SUMS`.
- [ ] Unpack; `lento --version` shows 1.0.0-rc1; `lento-gui` starts; man pages are in the tarball.
- [ ] `lento render song.wav -o out.wav --speed 70%` writes a file; the pitch is unchanged.

**2. Flatpak**
- [ ] `flatpak-builder` from the manifest installs (user install); `flatpak run io.github.erik_sundin_git.Lento` starts; icon and name are right in the app menu.
- [ ] `flatpak run --command=lento io.github.erik_sundin_git.Lento stems list` runs without a loader error (onnxruntime from source).
- [ ] Open a song from `~/Music` and one from elsewhere (portal); export beside the first; for the second the save dialog appears.
- [ ] Stems: download the model, split a short song, mute one stem; no dropouts (M-SPLIT from M5).
- [ ] Rubber Band uses the builtin FFT here: slow a song to 50 % and listen for artefacts or CPU trouble.

**3. GUI smoke (tarball or Flatpak)**
- [ ] Open a song (button and drag-and-drop); play, pause, seek.
- [ ] Set a loop by dragging on the waveform and with A/B keys; it repeats without a click or gap.
- [ ] Change speed (50-150 %) and pitch (+-3 semitones) while playing; no glitch at the loop wrap.
- [ ] Add a marker and jump to it; trainer strip (Ctrl+T) steps the speed and the chime sounds (M-TR from M5).
- [ ] Export the loop as WAV and as MP3; open the results in another player; check length and pitch.
- [ ] Quit and reopen: the session restores (loop, speed, markers).

**4. Orca (M6-06)**
- [ ] Start `orca`, open `lento-gui`: Orca reads the menu bar and transport buttons by name.
- [ ] Tab to the waveform: a named slider with the position as text; the playhead and (with a loop) both loop handles are named with times.
- [ ] In the stems panel each fader, M and S are named; changing a fader announces the value.
- [ ] Note anything unlabelled (an issue, not a 1.0 blocker unless the control is unusable).

**5. Swedish**
- [ ] Set `gui.language = "sv"` in `~/.config/lento/config.toml`; restart: menus, panels, dialogs, key help and errors are Swedish; no raw ids such as `menu-file`.
- [ ] `LANG=sv_SE.UTF-8 lento render` (no input) prints a Swedish usage error and exits 2; `lento --help` stays English (ADR 0010).
- [ ] Read the Swedish `cli-err-*` block in `crates/control/i18n/sv/lento.ftl`.
- [ ] `gui.language = "auto"` with `LANG=en_US.UTF-8` gives English.

**6. Docs and metadata**
- [ ] `man lento` and `man lento-render` open (from the tarball or `xtask man` output on `MANPATH`); text matches `--help`.
- [ ] README renders on GitHub with the screenshot visible; the install section matches what exists (Flathub only after M6-11).
- [ ] `docs/user/` pages open; the key tables match `?` in the GUI and in `lento play`.

**7. AUR and Nix (if time)**
- [ ] On Arch (or a container): `makepkg -si` from `packaging/aur/PKGBUILD` builds; `makepkg --printsrcinfo` equals `.SRCINFO`; the depends list is enough to run `lento`.
- [ ] `nix run github:erik-sundin-git/lento` starts the CLI.

**Result:** when every box passes, the leader records "owner exit test passed" in `M6.md`; the owner tags `v1.0.0-rc1`; M6-11 (Flathub PR) follows; `v1.0.0` is tagged when Flathub is live.
