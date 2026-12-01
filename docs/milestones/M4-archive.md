# M4 archive (closed issues and old notes)

Moved out of `M4.md` on 2026-12-01 to keep the handoff small. Read only when an issue points here.

## Handoff (read first; keep this section current)

_Last updated 2026-11-25 (session 6). **Merged to main:** M4-01 (ADR 0007 encoders; deviation `opusic-c` instead of `opus`, told to the owner), M4-02, M4-03, **M4-05** (2 independent Opus rounds; `mono_from` gating of the one-channel engine, `Chain::reset_effects()`, matrix snaps before the first `process`), **M4-07** (one review; orchestrator added loop-owns-settings store/restore in `save_loop`/`recall_loop` + `capture_loop_settings`, import validation, m3u fixes), M3B-03. `v0.1.0` tagged. Remote: `origin` = https://github.com/erik-sundin-git/lento (private); push `main` after merges.
**Notes for later issues:** M4-08 must call `Chain::reset_effects()` on hard seek and swap a 1-channel engine when `stretch_channels_pending()` asks (see `docs/api/dsp.md` "Chain effects"); `Recalled` now carries `pitch_semitones`/`cents`/`eq` (Some only with loop-owns-settings) for the engine/control to apply. SESS-024's "delete whole session" is not in `session` (check CLI `session reset --all`) — M4-23 audit. Flaky S7 GUI scenario test fixed (waits for every restored value).
**M4-R (rename to Lento) merged** (session 6): crates `lento-*`, binaries `lento`/`lento-gui`, env `LENTO_*`, `packaging/nix/lento-gui.desktop`, `packaging/icons/lento.svg`. Old `slowdown-session`/`slowdown-loops` files and `~/.config|~/.local/share/slowdown` are still read (`adopt_legacy_dir` in `config` and `session`). Use `-p lento-<crate>` everywhere; the vps scripts need no change. testkit now regenerates empty cached fixtures (a crash had left 0-byte files in `target/fixtures`).
**Session 9 (2026-11-26):** started M4-14b, M4-22, M4-24 in parallel (Sonnet, worktrees; helpers in session scratchpad `31f1b2a7…`). M4-23 after they merge. **Paused at 7 % battery (owner rule: <10 % pause all).** State: M4-14b 2 commits (code + snapshots), full check not run; M4-22 reviewed, fixes uncommitted in its worktree (z/Z volume, Y reset song, first-track mix_commands, HELP test), `key_tests::tui_bindings_are_unchanged` to update; user preset slots have no TUI key → DEFERRED; M4-24 done (exit 0 on host), review pending.
**Session 11 (2026-12-01):** vps check of main (`a7c7978`) started; M4-23 agent started (Sonnet, worktree, branch `agent/M4-23-qa-audit`; audit doc + scenario; orchestrator does the 20× flake runs after). Helpers in scratchpad `1c6bc926…`.
**Session 10 (2026-11-30):** merged M4-22, M4-14b, M4-24 (each green after merging main; pushed). Main check on the vps after the three merges: see Progress. **Next: M4-23** (QA audit, S9–S19, flake runs), then the owner's exit test. Owner notification rule: PushNotification + notify-send (memory); charging = keep working at any battery level.
**Session 8 → handover (2026-11-26).** Merged to main and pushed: Wave 4 (12, 15, 16, 17), M4-17c (trainer chime, `Command::PlayCue`), Wave 5 (18, 19, 20). Batch export of a playlist is wired (18 + 20). M4-18's export threads run at nice 5 (raw `setpriority`, independent Opus review passed; never raises an already-lower nice). The no-xrun test is a known vps flake (owner decision 2026-11-26). Worktrees: main only. Merged main passed the full vps check (2026-11-26); vps check dirs removed.
**Next session:** (1) **M4-14b** (Sonnet): Open/Recent/Settings from the header into the menu bar (owner decision above); re-record snapshots on the vps. (2) Wave 6: M4-22 terminal player parity, M4-24 loudness (optional), then M4-23 QA audit + S9–S19 flake runs (EXP-030 AC4, each file's own session in a playlist batch, is deferred to the audit). (3) Owner items in Backlog: real-time priority for the audio threads (ADR 0003), `snapshot_light` lavapipe crash.
**Helpers:** copy `vps-check.sh` and `vps-snap.sh` from the newest `/tmp/claude-1000/-home-erik-dev-asdcp/*/scratchpad/`. `vps-check.sh` now ends with `exit 0`, so read its printed `exit N` line. Don't use the old `vps-flake.sh` (no lock); use `~/flake-cli.sh` on the vps as the template (flock, `~/devshell`, idle then load).
**Agents ignore budget:** Wave 4 issues came in at 900–1,500 lines against 350–400. Ask for the split in the prompt.
**Next (was):** M4-04 (Ogg + Opus encoders) → Wave 3 (08→13, 09→10, 14 with the menu bar → 21). Agent limit is 8 (CLAUDE.md), but the collision rule still serialises `render/src/lib.rs` (04→06→09→10) and `engine` (08→13). Before M4-14: the orchestrator edits SPEC-GUI-001 for the menu bar (owner decision, session 6; needs no further approval). Helper scripts: copy `vps-check.sh`/`vps-snap.sh`/`vps-flake.sh` from the newest `/tmp/claude-1000/-home-erik-dev-asdcp/*/scratchpad/` into the session scratchpad.
Housekeeping done (main only, `cargo clean`, vps check dirs removed; vps disk 20 %)._

**Start of the session:**
1. `git status`; `git worktree list` (main only). "Needs the owner" is answered (2026-11-25).
2. Process, helper scripts (`vps-check.sh`, `vps-snap.sh`, `vps-flake.sh`), review rules and housekeeping: **as in `docs/milestones/M3.md` Handoff** ("Process", "Helper scripts"). Do not copy them here.
3. Use the common agent prompt of M3 "Wave 3 prompts", with the M4 issue number. Add "read the spec IDs named in the issue" and the "collision rule" below.

**Collision rule (all waves).** Parallel agents never edit the same file:
- `crates/control/src/lib.rs` and `docs/api/control.md`: each agent adds its own module file, keeps `lib.rs` edits to `pub mod`/`pub use` lines and writes its own `##` section in the pack. Conflicts are unions: keep both sides.
- `crates/dsp/src/chain.rs`: only **M4-05** edits it. M4-02 and M4-03 are standalone modules (`eq.rs`, `matrix.rs`).
- `crates/engine/src/*`: only one engine issue runs at a time (M4-08, then M4-13, same agent).
- `crates/session` schema: only **M4-07** changes the model. Later issues use its fields.
- `crates/render/src/lib.rs` (`Format`, `Settings`): M4-04, 06, 09, 10 run in that order, never together.
- `apps/gui/src/app.rs` (panel registration): each GUI panel is its own file; `app.rs` gets one `mod`/`show` line per panel.
- `Cargo.lock`, `flake.nix`, `deny.toml`: take main's version and re-run `cargo update -w`/`nix flake check`, then keep both additions.


## Needs the owner (answer before Wave 0)

Each item has a recommended default. Items 1–4 are dependencies: CLAUDE.md rule 5 requires an ADR and your approval before any of them is added. The ADR (M4-01) carries the `cargo deny` licence output.

**New crates and native libraries**
1. **Ogg Vorbis encoder.** Needs an ADR. Choice: `vorbis_rs` (a Rust wrapper of libvorbis, BSD-3; wrapper MIT) with the `ogg` crate (BSD-3) for the container. There is no mature pure-Rust Vorbis encoder. Licences are GPL-3 compatible (verify with `cargo deny`). The flake needs `libvorbis`/`libogg` or the bundled build. **Default: yes.**
2. **Opus encoder.** Needs an ADR. Choice: the `opus` crate (MIT/Apache-2.0) over libopus (BSD-3), plus the `ogg` crate for the `.opus` container. libopus is already built (bundled) for decoding by `symphonia-adapter-libopus` (M1, approved): reuse it so there is one copy. **Default: yes.**
3. **MP3 encoder (LAME).** Needs an ADR. LAME is LGPL-2.0+, which GPL-3 can include. Candidate crate: `mp3lame-encoder` (wraps libmp3lame; check its licence with `cargo deny`). SPEC-EXP-011 AC3 makes it an **optional cargo feature `mp3`**; without it, asking for MP3 gives an error naming the feature. The MP3 patents have expired. **Default: yes, feature off in the default build, on in the Nix package and release builds.**
4. **FFmpeg for video files.** The spec (SPEC-PLAY-001 AC2) and PLAN say "video through the FFmpeg feature". ADR 0002 and the `decode` pack show that **Symphonia already reads the audio track of MP4/MOV/M4V and MKV/WebM** (`isomp4`, `mkv` features are on, with our own trims), and Opus and AAC-LC are done (M1-04b). FFmpeg is only needed for HE-AAC, WMA and rare containers. **Default: no FFmpeg dependency in M4.** M4-21 proves video input with test files generated by code; HE-AAC and WMA stay DEFERRED (clear error pointing to a future FFmpeg feature). If you want FFmpeg anyway: a separate ADR, a `ffmpeg` cargo feature (system LGPL build from the flake, never a non-free build, rule 5), and one extra issue (~350 lines, Sonnet, review).
5. **Audio CDs (S17).** No spec requirement exists (`SPEC-PLAY-001` has none), PLAN says "later", and it needs a drive and a library (libcdio or cdparanoia) that cannot be tested headless. **Default: DEFER past 1.0**; document "rip to FLAC with any ripper, then open the files".
6. **Playlist formats.** `.m3u`/`.m3u8` (SPEC-SESS-025 AC2) are written by hand: no new crate. `.pls`, `.wpl` and iTunes/WMP libraries are "later" in the inventory. **Default: m3u/m3u8 only; the rest DEFERRED.**
7. **Loudness normalisation (SPEC-DSP-040, R128).** `ebur128` (MIT) exists, but K-weighting plus gating is about 150 lines of public-standard maths. **Default: write our own, no dependency, as the optional M4-24 (Sonnet). DEFER if you want M4 smaller.**

**Public API changes (small, additive)**
8. **Engine.** New `Command`s: `SetEq`, `SetEqBypass`, `SetChannelMode`, `SetBalance`, `SetLimiter`, `SetRewindOnStop`, `SetStartDelay`, `SetLoopCount`, `SetMonoProcessing`; `SetVolume` accepts up to +12 dB; `Params` gains fields (it is `#[non_exhaustive]`); `PlayerSnapshot` gains the limiter's gain reduction. **Default: approve** (M4-08, M4-13).
9. **Render.** `Format` gains `Ogg`, `Opus`, `Mp3`; `Settings` gains EQ, channel mode, balance, gain, fades and normalise; `ExportJob` gains quality or bitrate; a batch API. **Default: approve** (M4-04, 09, 10).
10. **Session.** New fields (balance, channel mode, rewind-on-stop, per-loop trainer best, "loop owns settings", playlist list) are **additive with serde defaults, no schema version bump**, like `gap_unit` in M2. The `1.0` freeze of format version 1 stays in M7. **Default: approve.**
11. **Config.** User EQ presets (10 numbered slots plus named), `[export]` defaults, rewind-on-stop, apply-volume-to-export, loop playlist, start delay. The `toml_edit` writer is already approved. **Default: approve.**
12. **No new internal crate.** The playlist model and m3u code go into `session` (a `playlist` module); GUI/TUI actions go into `control`. CLAUDE.md needs no change. **Default: approve.**

**Scope questions**
13. **Loudness, hold-to-play, remapping.** Hold-to-play (PLAN M4) is defined in SPEC-INPUT-010 AC5 together with remappable keys, which PLAN puts in M6. `Key` has no release event. **Default: DEFER hold-to-play to M6** (it needs the binding table rebuilt there).
14. **S13 (centre cancel / vocal removal).** You dropped it. The specs have only the channel modes (`stereo/left/right/mono/swap/invert`) and a "Vocal cut" EQ preset. **Default: S13 is narrowed to those; the research CLI's `--karaoke` is not built.**
15. **Inventory rows owned by later milestones.** MIDI, HID pedals, programmable keys, MPRIS and global hotkeys are M6; HiDPI and accessibility are M6/M7. **Default: the audit marks them "M6/M7", not DEFERRED.**
16. **`--type raw`** appears in `cli.md` but has no AC in `export.md`. **Default: DEFER** (WAV 32f covers it).
17. **Formant preservation** (SPEC-PLAY-030 AC6, `[v1]`, off by default) needs a `Stretcher` trait change (Rubber Band has the option; Signalsmith may not). **Default: implement behind a default method on the trait (no-op for engines without it) in M4-13b; DEFER if the engine API is a concern for mobile.**

**Spec gaps and contradictions found while planning** (no spec edit is made here; the owner approves any change to `docs/spec/`):
- **A. Limiter:** PLAN lists it under M4, but SPEC-DSP-030/031 are `[MVP]` and `dsp::limiter` is already built and in the chain (M1). M4 adds only the v1 parts: +12 dB volume (SPEC-PLAY-050), the gain-reduction meter and clip light (DSP-030 AC4), the settings switch in the GUI.
- **B. S9–S19 vs the milestones:** S18 (hands-free) is M6; S19 (terminal player) was done in M2, and M4 only checks parity. The PLAN exit "S9–S19 pass" should read "S9–S17 and S19".
- **C. Video:** PLAN and SPEC-PLAY-001 AC2 say FFmpeg, ADR 0002 says Symphonia already covers it (item 4).
- **D. Hold-to-play** sits in the M6 spec but in the M4 plan (item 13).
- **E. Karaoke:** S10 (presets hold "karaoke settings"), S13 and CLI use case 6 still mention it (item 14).
- **F. EQ size:** S12 says "parity is about 31 bands, 10 is acceptable"; the spec has 10 bands (DSP-010), and the inventory says 7. The spec wins; no conflict in practice.
- **G. `E` (EQ bypass) and `B` (process bypass) keys** were DEFERRED from M3 (M3-09 backlog); SPEC-GUI-020 lists `E` as `[v1]`. M4-12 adds both actions.
- **H. SPEC-EXP-003 AC3** ("always stereo") and the `left`/`right`/`mono` modes (stretcher works on one channel, output both ears): consistent, but say so in a test comment.
- **I. SPEC-PLAY-001 AC2 `[v1]`** lists Opus, AIFF and ALAC: already decoded since M1. M4-21 adds the missing tests only.

## Waves and dependencies

```
Wave 0  M4-01 ADR 0007: encoders (+ FFmpeg decision), flake, deny.toml      (orchestrator; owner approval)
Wave 1  02 EQ filters (dsp)   03 channel matrix + balance (dsp)   04 Ogg + Opus encoders (render)        [01]
Wave 2  05 chain integration + limiter meter [02,03]   06 MP3 feature [04]   07 session schema [01]
Wave 3  08 engine commands [05,07] -> 13 engine playback extras (same agent)
        09 render settings: EQ/channel/gain/fades/normalise [05] -> 10 loop repeats, trainer, split by markers (same agent)
        14 GUI shell: sidebar, drawer, bottom sheet [01]   21 video + format tests [01] (same agent, after 14)
Wave 4  12 control actions [08,13] -> 15 EQ & Mix panel [12,14]       (same agent)
        11a CLI render flags [09,10] -> 11b `batch` [11a]             (same agent)
        16 Loops & Markers drawer + loop helpers [14] -> 17 trainer panel + extras [16]   (same agent)
Wave 5  18 Export panel (background) [10,11b,14]   19 stage mode [14]   20 playlists [07,12,14]
Wave 6  22 terminal player parity [12]   24 loudness (optional) [05]   23 QA: audit, S9-S19, flakes [all]
Then    owner exit test -> fixes
```

At most 8 coding agents at once (owner, 2026-11-25; was 3). Parallel agents still never edit the same file (collision rule), so issues that share a file stay serial. One agent takes related issues back to back (arrows). Wave 3 has three agents, Wave 4 three, Wave 5 three; Wave 6 two plus the QA agent at the end. M4-01 and the owner's answers gate everything. M3B may run beside Waves 1–2.

Where agents would collide anyway: Wave 4 (all three add `control` modules: 12 `mix.rs`, 16 `drawer.rs`, 17 `trainer_ui.rs`); Wave 5 (18 `export.rs`, 19 `stage.rs`, 20 `playlist.rs`, all in `control` and `apps/gui/src/app.rs`). Follow the collision rule; the orchestrator merges them one by one with a vps check after the last.

## Issues

Model and review tier follow CLAUDE.md:
- **Opus + independent Opus reviewer** (one pass; up to 2 rounds if must-fix findings remain): `rt-critical`, `unsafe`/FFI, engine threading, DSP maths.
- **Sonnet + one review pass** (the orchestrator fixes small findings): CLI/config wiring, GUI, render and IO plumbing.
- **Test-only and docs-only:** the orchestrator checks the diff.

Every issue: tests first from the ACs, ≤ ~400 changed lines (the a/b split goes in the prompt; agents overshoot by up to 50 %), SPDX headers, and the context pack in `docs/api/` updated when a public API changes. No logging, locks or allocation in `rt-critical` code.

### M4-01 ADR 0007: encoders, dependencies, flake (orchestrator; owner approval)
- ADR `docs/adr/0007-export-encoders.md`: items 1–4 of "Needs the owner" (Ogg, Opus, MP3, FFmpeg decision) with `cargo deny` licence output, size and build impact, and the determinism result of a 10-line spike per encoder.
- Add the approved crates to the workspace, native libraries to `flake.nix` (`libvorbis`, `libogg`, `lame` if needed), `deny.toml` exceptions if any. MP3 stays an optional feature of `render` (`mp3`), forwarded by `lento-cli`/`lento-gui`.
- Specs: none (infrastructure). CLAUDE.md rule 5.

### M4-02 `dsp`: graphic EQ (Opus, `rt-critical`; independent review)
- `dsp::eq`: `Eq::new(rate, channels)`, `set_band(i, gain_db)`, `set_preamp(db)`, `set_bypass(bool)`, `process(&mut [&mut [f32]])`. RBJ coefficients, per-parameter ramp (≤ 20 ms), bands above 0.45 × rate off, all-zero = bypass, auto-preamp helper (`-0.5 × max positive gain`), the six built-in presets as `const` tables, and `nearest_band(freq_hz)` for the CLI list `"60:+3,1k:-2"`.
- Tests: the measured gains of DSP-010 AC5/AC6 on sines at 44.1/48/96/192 kHz; bypass null within -120 dBFS (DSP-011 AC1); sweep -12→+12 dB in 100 ms with the click detector (DSP-002 AC1); `assert_no_alloc` around `process` and around a parameter change (DSP-002 AC2); proptest for stability (no NaN, bounded output) under random gains.
- Specs: SPEC-DSP-002, DSP-010, DSP-011, DSP-012 AC1/AC3/AC4. ~380 lines. Files: `crates/dsp/src/eq.rs`, `lib.rs` (one `pub mod` line), `docs/api/dsp.md`.

### M4-03 `dsp`: channel matrix, balance, mono processing (Opus, `rt-critical`; independent review)
- `dsp::matrix`: `ChannelMode {Stereo, Left, Right, Mono, Swap, Invert}`, balance -100…+100, one ramped 2×2 matrix (~10 ms), the formula of PLAY-051 AC1; `Matrix::mono_source()` tells the chain when one channel is enough for the stretcher (PLAY-052 AC3); the mono-processing option (PLAY-042) as a flag.
- Tests: each mode against its matrix within 0.01 dB (PLAY-052 AC1); balance -100 on a sine in R only gives < -90 dBFS (PLAY-051 AC2); ramp has no click (AC2); `assert_no_alloc`; mono input passes through unchanged.
- Specs: SPEC-PLAY-051, PLAY-052, PLAY-042. ~280 lines. Files: `crates/dsp/src/matrix.rs`, `lib.rs`, `docs/api/dsp.md`.

### M4-04 `render`: Ogg Vorbis and Opus encoders (Sonnet; one review)
- `Format::{Ogg, Opus}` (+ `extension()`, `from_path`, quality 0–10 default 6; bitrate 32–256 default 128, resample to 48 kHz, EXP-011 AC1/AC2). Encoders in `crates/render/src/{ogg,opus}.rs`. Tags as Vorbis comments (`title`, `artist`, `album`, `tracknumber`; EXP-012 AC1/AC2). Temp file then rename (EXP-031 AC4); cancel leaves nothing.
- Tests (generated sine, no fixtures): decode the output with `lento-decode` and check length ±1 ms of the expected value (Opus: pre-skip removed), pitch within ±3 cents, tags present, the title suffix, cancel leaves no file, same input twice gives the same decoded samples.
- Specs: SPEC-EXP-011 AC1/AC2, EXP-012, EXP-002 (as noted). ~350 lines. Files: `crates/render/`, `docs/api/render.md`.

### M4-05 `dsp`: chain integration, volume to +12 dB, limiter meter (Opus, `rt-critical`; independent review)
- `Chain` runs matrix (before the stretcher; one-channel path when the matrix allows it), then EQ after the stretcher and before count-in/volume, as SPEC-DSP-001. Setters: `set_eq_*`, `set_channel_mode`, `set_balance`, `set_limiter`; volume range to +12 dB; the limiter exposes `gain_reduction_db()` (atomic-friendly value) for the meter and clip light (DSP-030 AC4).
- Tests: DSP-001 AC1 (+1 kHz boost with pitch +3 st boosts 1 kHz in the output); AC2 (EQ change heard within 50 ms in `best`); DSP-030 AC1 with +12 dB EQ and +12 dB volume stays ≤ -1 dBFS; neutral chain still nulls (PLAY-021 AC1); live vs render residual with EQ + mono on (EXP-001 AC1); `assert_no_alloc` over a long run with parameter sweeps; stretcher CPU lower in `left`/`right`/`mono`.
- Specs: SPEC-DSP-001, DSP-002, DSP-030 AC1–AC4, PLAY-050 AC1, PLAY-052 AC3, EXP-001 AC1. ~350 lines. Files: `crates/dsp/src/chain.rs` only (plus its tests), `docs/api/dsp.md`.

### M4-06 `render`: MP3 via LAME, optional feature (Sonnet; one review)
- `Format::Mp3` behind feature `mp3`: VBR quality 0–9 (default 2) or CBR 128–320 (EXP-011 AC3), ID3v2 tags, LAME gapless header (Xing/LAME tag) so our decoder trims it back to the exact length. Without the feature, `Format::from_path("x.mp3")` gives an error that names the feature.
- Tests (feature on and off): decode round trip, length ±1 ms after trim, tags, the no-feature error text, CBR bitrate within 5 % of the target.
- Specs: SPEC-EXP-011 AC3. ~250 lines. Files: `crates/render/src/mp3.rs`, `Cargo.toml` features, `docs/api/render.md`.

### M4-07 `session`: additive schema for v1 fields (Sonnet; one review)
- Add with serde defaults, no version bump: balance, channel mode, `rewind_on_stop_s`, EQ preamp and bypass (the `Eq` struct may already hold bands; check), "loop owns settings" and per-loop pitch/EQ (LOOP-020 AC4), per-loop trainer progress and personal best (TRAIN-002 AC2/AC3), song notes, playlist list (paths, order, per-track key) and playlist settings (auto-advance, loop playlist). Export/import of loops and markers as JSON (LOOP-020 AC7), reset song (SESS-024).
- `playlist` module: model, add/remove/reorder, `.m3u`/`.m3u8` read and write (relative paths, `#EXTINF`, UTF-8 for m3u8, Latin-1 fallback for m3u), missing-file entries kept and greyed.
- Tests: old v1 files load unchanged and re-save with defaults; round trips; migration test from the M3 fixture; m3u parse of odd files (CRLF, BOM, comments, missing files); reset keeps loops and markers.
- Specs: SPEC-SESS-024, SESS-025 AC1/AC2, SESS (fields list), LOOP-020 AC4/AC7, TRAIN-002 AC2/AC3. ~380 lines; split if over: **07a** fields and reset, **07b** playlist module. Files: `crates/session/`, `docs/api/session.md`.

### M4-08 `engine`: effect commands and snapshot (Opus, `rt-critical`; independent review)
- Commands of item 8 for the effects: `SetEq{band, db}`, `SetEqPreamp`, `SetEqBypass`, `SetChannelMode`, `SetBalance`, `SetLimiter`, `SetVolume` to +12 dB. Parameters reach the DSP thread through the existing lock-free channel (no new lock); `PlayerSnapshot` gains `limiter_gr_db`; `Params` gains the new fields; events echo changes like the loop commands do.
- Tests: each command changes the chain (null-backend capture shows the effect); no allocation in the callback (`assert_no_alloc`, existing harness); snapshot shows the gain reduction at +12 dB volume; changing parameters during playback causes no xruns on the fake device; command order is kept.
- Specs: SPEC-DSP-001/002, PLAY-050/051/052, DSP-030 AC4/AC5. ~350 lines. Files: `crates/engine/`, `docs/api/engine.md`. Owner approval for the API (item 8).

### M4-13 `engine`: playback extras (Opus; independent review; the M4-08 agent, right after it)
- **13a:** rewind on stop (0–99 s, PLAY-010 AC3), end-of-song with the playlist hook (an `Event::SongEnded`; the frontend decides what to load, PLAY-010 AC4), start delay 0–30 s and loop count 1–999 then stop at B (LOOP-013), speed-preset and pitch toggles as `control`-side logic over `SetSpeed`/`SetPitch` (PLAY-020 AC6, PLAY-030 AC5; no engine change).
- **13b (optional, item 17):** formant preservation flag on the `Stretcher` trait (default no-op), and `SetFormant`.
- Tests: stop with rewind 5 s lands on `last_start - 5` (clamped at 0); the loop count stops exactly at B and leaves the position there; the start delay is silence of the right length and a seek during it cancels it; `SongEnded` fires once; no allocation in the callback.
- Specs: SPEC-PLAY-010 AC3/AC4, PLAY-030 AC6 (formant), LOOP-013. 13a ~300 lines, 13b ~150.

### M4-09 `render`: effects, gain, fades, normalisation (Sonnet; one review)
- `Settings` gains EQ, channel mode, balance, `gain_db` (EXP-004, only when set), fade-in/out 0–30 s, and peak normalisation to a level (default -1 dBFS) as a second pass after the limiter (EXP-022). They drive the same `Chain` setters as the engine.
- Tests: EXP-001 AC1 with EQ and mono; EXP-003 AC1 (balance, channel mode and EQ apply; volume does not unless `gain_db`); fade shapes and lengths; normalised peak within 0.1 dB of the target; output length unchanged by effects; determinism of WAV/FLAC (EXP-002).
- Specs: SPEC-EXP-001/002/003 AC1, EXP-004, EXP-022. ~300 lines. Files: `crates/render/src/{lib,driver}.rs`.

### M4-10 `render`: loop repeats, trainer export, split by markers (Sonnet; one review; the M4-09 agent)
- The `LoopExport` struct already exists (M2). Add: N up to 999 with the lengths of EXP-021 AC3 verified, `export as trainer` (each pass at the trainer speed, with a configurable count at the target; EXP-021 AC4), and `split_by_markers` (EXP-023: regions, the last region to the end, a pre-first-marker region only if over 1 s, `{marker}` in the name template).
- Tests: output length formula of AC3 with pre-roll, count-in and gaps at 65 %; the trainer worked example of TRAIN-001 AC8 rendered pass by pass; N markers give N+1 or N files with the right names; the wrap is crossfaded (seam click detector).
- Specs: SPEC-EXP-021, EXP-023, LOOP-002. ~350 lines.

### M4-11 CLI: render flags and `batch` (Sonnet; one review)
- **11a** (render flags): `-t ogg|opus|mp3`, `--bitrate`, `--quality`, `--eq "FREQ:GAIN,…"`, `--eq-preset NAME`, `--preamp`, `--channel`, `--balance`, `--gain`, `--fade-in/--fade-out`, `--normalize [DB]`, `--repeat N`, `--loop-count`, `--trainer`, `--split-markers`, `--name-template`, `--speed 60,70,85` (one output per speed), and the same effect flags on `play`. User EQ presets from the config.
- **11b** (`batch`): `lento batch INPUTS... --out-dir DIR -j N`, globs, per-file session (loops and markers by name, EXP-030 AC4), progress per file on stderr, exit 8 on any failure, cancel on Ctrl+C within 1 s, `--json` summary. Also `session export/import/edit` (CLI-020 area).
- Tests: clap parse tests; end-to-end render of each flag on a generated file; batch of 6 files with 1 corrupt: 5 outputs, exit 8, summary names the failure; `-j 1` and `-j 4` give identical outputs; refuses to overwrite without `-y` (exit 5); output equal to input refused.
- Specs: SPEC-CLI-020 and the `[v1]` flags of `cli.md` (render, play), SPEC-EXP-030, EXP-031. 11a ~400, 11b ~380 lines. Files: `apps/cli/src/{args,render,batch}.rs`. **`lento batch` threads: 20× idle and load on the vps.**

### M4-12 `control`: actions for EQ, mix, bypass, rewind (Sonnet; one review)
- Add toolkit-free `Action`s and `View` state: EQ band step and set, preamp, `ToggleEq` (`E`), `ToggleBypass` (`B`), preset recall and store (slots 1–10; `gui.md` has no keys for them, so propose keys that do not clash with `1`–`9` loop slots and list them in the PR for the owner), channel mode cycle, balance, volume step to +12 dB, reset song, speed-preset and pitch toggles. The planner (`plan`) turns them into engine commands; `gui_map` and `tui_map` get the keys from SPEC-GUI-020. In its own module (`mix.rs`).
- Tests: one table-driven test per binding (key → action → engine commands on a `NoAudio` engine); `View` stays optimistic (`note_sent`); the key help table (`HELP`) lists the new keys; SPEC-LOOP-001 AC2 regression still passes.
- Specs: SPEC-GUI-020 `[v1]` rows (`E`, `B` if tagged), SPEC-INPUT-001, DSP-012 AC2, PLAY-020 AC6, PLAY-030 AC5, SESS-024. ~380 lines.

### M4-14 GUI shell: sidebar, drawer, bottom sheet (Sonnet; one review)
- `apps/gui/src/{sidebar,drawer}.rs`: a collapsible sidebar (`Ctrl+B`), a tabbed drawer (`Ctrl+D`) with empty tabs Loops & Markers, EQ & Mix, Trainer, Export; below 900 px the drawer becomes a bottom sheet, usable down to 800×480 (GUI-001 AC2). Panel state is restored from config. Registered with one line in `app.rs` per panel.
- Tests: kittest snapshots of the three themes with the drawer open, at 1280×720 and 800×480; no primary control under 44 px; the practice row at 800 px no longer overflows (M3 backlog item); toggling the drawer keeps the waveform's x-axis mapping (clicks still seek correctly).
- **Menu bar** (owner, session 6; SPEC-GUI-001 `[v1]` menu bar + AC3): File / Edit / View / Playback / Help in `apps/gui/src/menu.rs`; each entry is a `control` action from `gui_bindings()` and shows its shortcut; inapplicable actions are greyed. Test: each entry sends the same action as its key; snapshot with a menu open.
- Specs: SPEC-GUI-001 `[v1]` (incl. AC3), GUI-014, GUI-030. ~380 lines + menu ~200; split **14a** sidebar/drawer/sheet, **14b** menu bar.

### M4-15 GUI: EQ & Mix panel (Sonnet; one review; the M4-12 agent)
- Ten band sliders (vertical, 0.5 dB steps, double-click resets), preamp, bypass, preset menu with user slots, balance, channel mode, volume to +12 dB, limiter switch with a gain-reduction meter and a clip light (DSP-030 AC4). Keyboard focus and typed entry go through the shared value-control widget from M3-08b.
- Tests: kittest for each control → engine command; the preset menu applies the six built-ins; the meter shows the snapshot value; bypass keeps band values; snapshot per theme.
- Specs: SPEC-GUI-014 (EQ & Mix), DSP-010/011/012, PLAY-050/051/052, DSP-030 AC4. ~400 lines.

### M4-16 GUI: Loops & Markers drawer and loop helpers (Sonnet; one review)
- The drawer lists loops and markers with times, editable name/A/B fields, trainer progress and personal best (GUI-013 AC4); loop between markers i and i+1 and Shift-click two markers (MARK-002 AC3, GUI-010 AC6); halve/double, shift by its length, reset to start/end (LOOP-004 AC1–AC4, incl. 50-step undo/redo on `Ctrl+Z`/`Ctrl+Shift+Z`, in `control/undo.rs`); the 0.5 s audition after a nudge (LOOP-003 AC5); export/import of loops and markers as JSON; snapping to markers and zero crossings (GUI-010 AC5 `[v1]`).
- Tests: undo/redo 50 steps; double stops at the song end; shift keeps the length; edits through the drawer go through `session` ops and autosave; audition plays 0.5 s then returns.
- Specs: SPEC-LOOP-003 AC5, LOOP-004, LOOP-020 AC7, MARK-002 AC3, GUI-010 AC5/AC6, GUI-013 AC4. Split: **16a** drawer + marker loops, **16b** helpers + undo. ~400 lines each.

### M4-17 GUI: Trainer panel and extras (Sonnet; one review; the M4-16 agent)
- The panel of SPEC-GUI-014: start, target, step, every N, Start and Reset, other target actions (stop, or ramp again; TRAIN-001 AC5 `[v1]`), manual gate with `Ctrl+Enter` (TRAIN-002 AC1), resume from the saved speed per loop (AC2), personal best (AC3), a soft chime at the target (AC4, setting). Replaces the M3-15 popover (keep the one-line summary in the practice row).
- Tests: the worked example of TRAIN-001 AC8 through the panel; the manual gate holds the speed until confirmed; the best is stored and shown; the chime is a setting and plays once.
- Specs: SPEC-TRAIN-001 AC5, TRAIN-002 AC1–AC4, GUI-014. ~350 lines. The chime is a generated sine burst through the engine's click path (no audio file).

### M4-18 GUI: Export panel with background export (Sonnet; one review)
- Format, quality or bitrate, rate, bits, range (song / range / loop × N), gap and count-in, fades, normalise, name template and destination, `Ctrl+E`. Runs `render::export` on its own thread with progress (≥ 1/s) and cancel; asks before overwriting (EXP-031 AC2). A "Batch export playlist…" entry in the playlist menu uses the M4-11b batch code.
- Tests: kittest export of a generated song to each format; playback continues with 0 xruns during an export (null backend, EXP-040 AC3); cancel within 1 s leaves no partial file; the overwrite prompt; the title suffix is shown in a preview.
- Specs: SPEC-GUI-014 (Export), EXP-030 AC1, EXP-031, EXP-040. ~400 lines. The export thread and its channel get a 20× flake run on the vps.

### M4-19 GUI: stage mode (Sonnet; one review)
- `F11`/`Esc`: hide sidebar and drawer, scale waveform, transport and readouts to about 2×; speed, pitch and time in 32–72 px tabular numerals with the active loop name beside them; targets ≥ 64 px; one accent colour. No new state in the engine.
- Tests: kittest snapshot per theme; the minimum target size is 64 px; the waveform and keys behave as in the normal view (click-to-seek, `[`, `]`); leaving restores the previous layout.
- Specs: SPEC-GUI-003, GUI-001. ~250 lines.

### M4-20 Playlists in the window and the terminal (Sonnet; one review)
- Sidebar playlist list: add (dialog and drop), remove, reorder (drag and `Ctrl/Shift+Up/Down`), save, import and export `.m3u`/`.m3u8`; each track keeps its own session; auto-advance on or off and loop playlist; **reset settings on track change** is the default because each song loads its own session. The next track is preloaded by `control` on `Event::SongEnded` (M4-13a). The TUI gets `--playlist FILE` and next/previous keys.
- Tests: the order is kept after reorder and reload; auto-advance on the null backend; the missing entries are greyed and removable; a track change restores that track's speed and loop; the m3u round trip; the loop-playlist wrap.
- Specs: SPEC-SESS-025, PLAY-010 AC4, SESS-023 (recent list). ~400 lines; split **20a** control + session wiring, **20b** GUI list.

### M4-21 Input formats and video files (Sonnet; one review)
- Tests (and small fixes) for SPEC-PLAY-001 AC2 `[v1]`: Opus, AIFF, ALAC, and the audio track of MP4/MOV/M4V and MKV/WebM generated by code or from CC0 fixtures in the manifest. The audio of a video file opens with the encoder delay removed (rule 4), the title shows the file name, a video with no audio track gives a clear error, and HE-AAC gives the "needs FFmpeg" error of ADR 0002. If the owner approves FFmpeg (item 4), this issue grows into the feature (separate review, probe order: Symphonia first, FFmpeg for what it refuses).
- Specs: SPEC-PLAY-001 AC2/AC4. ~250 lines (tests mostly). Files: `crates/decode/tests/`, `docs/testing/fixtures.md`.

### M4-22 Terminal player parity (Sonnet; one review)
- The effect keys of M4-12 in `tui_map` (EQ preset, bypass, channel mode, balance, volume to +12 dB), a one-line EQ/mix status, `--eq*`, `--channel`, `--balance`, `--gain` on `play`, the loop helpers and playlist keys (S19: "same transport, speed and loop keys as the GUI"). `HELP` stays generated from the shared table.
- Tests: the key-trace tests of `apps/cli/src/play/tests.rs` extended; the help table lists every bound action; `--no-tui` plain output mentions the effects.
- Specs: SPEC-CLI-012, INPUT-001 AC1–AC3, S19. ~300 lines.

### M4-23 QA: AC audit, S9–S19 scenario, flakes (Sonnet; test-only, the orchestrator checks)
- **`docs/milestones/M4-ac-audit.md`** in the M3 format: every `[v1]` AC of the issues' specs (TESTED / DEFERRED / manual), plus the inventory table (item 15). Gaps become small fix issues (M4-25…).
- A kittest end-to-end scenario for S9–S17: markers and marker loops, saved loops, trainer through the panel, EQ preset, channel mode, export of a loop ×4 to FLAC and Ogg, playlist with auto-advance, stage mode on and off. S19 through the terminal key trace; S18 is M6.
- The 20× idle and load flake runs (the exit list) and the timing check: the GUI stays under the M3 frame-time budget with the drawer open (p99 < 4 ms at 1920 px).
- Manual list for the owner: listen to the six EQ presets and `left`/`right`/`mono` on real music; a Bluetooth headset with the limiter at +12 dB; export playback in a player on a phone; stage mode readable from 2–3 m.

### M4-24 (optional) `dsp`: loudness normalisation (Sonnet; one review)
- EBU R128 integrated loudness (K-weighting, gating) measured in the waveform scan or on load, an optional per-song gain to about -16 LUFS, off by default (DSP-040); a `--loudness` render flag. No dependency (item 7). Off if the owner defers it.
- Tests: the EBU reference tones (generated) read within ±0.1 LU; silence gives no gain; the gain is not applied twice with `--normalize`.
- Specs: SPEC-DSP-040. ~300 lines.

## Progress

| Issue | Wave | Model | Status |
|---|---|---|---|
| M4-01 | 0 | orchestrator | merged (ADR 0007) |
| M4-02 | 1 | Opus (rt) | merged (14 tests; coefficients in `process`, accepted) |
| M4-03 | 1 | Opus (rt) | merged (17 tests; Hermite ramp, `mono_now`) |
| M4-04 | 1 | Sonnet | merged (own resampler `render/src/resample.rs`, kernel scales on downsampling; Opus review, 1 fix round) |
| M4-05 | 2 | Opus (rt) | merged |
| M4-06 | 2 | Sonnet | merged (`FlushGap` + LAME tag, sample-exact; hand-written ID3v2.4; xtask `--features mp3` step waits for the owner) |
| M4-07a/b | 2 | Sonnet | merged |
| M4-08 | 3 | Opus (rt) | merged (2 independent rounds; new chains snap volume/EQ; `FxCells` seqlock; `Params` stays exhaustive) |
| M4-13a/b | 3 | Opus | merged (rewind from the stop position per PLAY-010 AC3, not `last_start`; speed-preset/pitch toggles moved to M4-12) |
| M4-09 | 3 | Sonnet | merged (EXP-001 vs a hand-built Chain; engine null-backend capture with effects is a follow-up) |
| M4-10 | 3 | Sonnet | merged (pre-roll plays under the count-in; SPEC-EXP-021 AC3 amended, owner approved) |
| M4-14 | 3 | Sonnet | merged (menus File/Edit/View/Playback/Help; sheet is `Panel::bottom`) |
| M4-21 | 3 | Sonnet | merged (video MOV/M4V/MKV/WebM tests, WMA → needs-FFmpeg error; AAC-in-MKV keeps 256 end frames, documented) |
| M4-12 | 4 | Sonnet | merged session 8 (one review: keys clash-free) |
| M4-15 | 4 | Sonnet | merged session 8 (user presets in `[eq.presets.N]`, GUI only; CLI/TUI has no preset recall) |
| M4-11a/b | 4 | Sonnet | merged (`--vbr-quality`; batch: existing output = failed file, exit 8; `docs/api/cli.md` new; batch flake loop 20/20 idle + 20/20 load on the vps) |
| M4-16a/b | 4 | Sonnet | merged session 8 (one review, nits fixed or in backlog) |
| M4-17 | 4 | Sonnet | merged session 8 (~970 lines; review: ramp-again double fire fixed, AC8 tested via the gate; chime not audible, owner decision pending) |
| M4-17c | 5 | Opus (rt) | merged session 8 (`Command::PlayCue`; independent Opus review, no must-fix) |
| M4-18 | 5 | Sonnet + Opus | merged (export panel, background export at nice 5, playlist batch export; EXP-030 AC4 deferred to M4-23) |
| M4-19 | 5 | Sonnet | merged (stage mode) |
| M4-20a/b | 5 | Sonnet | merged (playlists, `Ctrl+N`/`Ctrl+P`) |
| M4-22 | 6 | Sonnet | merged 2026-11-30 (`c526355`); terminal keys `z`/`Z` volume, `Y` reset song; user preset slots have no terminal key (DEFERRED) |
| M4-14b | 5 | Sonnet | merged 2026-11-30 (`39ef8ce`) |
| M4-24 | 6 (optional) | Sonnet | merged 2026-11-30; export only (see Backlog: live loudness) |
| M4-25 | 7 | Sonnet | started |
| M4-26 | 7 | Sonnet | started |
| M4-27 | 7 | Sonnet | started |
| M4-23 | 6 | Sonnet (test-only) | merged 2026-12-01 (`0681315`); audit `M4-ac-audit.md`, gaps G1–G13 await the owner; 20× flake runs not done yet |

