<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# M7 acceptance audit · 2026-12-29

**Open.** The generated signals meet the [measurement criterion](M7.md#goal-and-exit-criteria).
The listening test, desktop checks and release integration remain open. Record the build,
test material, hardware and result beside each check before signing off.

Local `cargo xtask check` passed including Qt under Xvfb. The manual report below also passed.
Master CI run 52451362411 covers PR #6 at 84ec0cc. M7-30 and this audit have local results only.

## Evidence by issue

| Issue | Evidence | Remaining work |
|---|---|---|
| M7-01, 02 | [Model research](../research/vocals-lead-backing.md), [ADR 0011](../adr/0011-lead-backing-vocals.md) | Keep second-pass weights user-installed. |
| M7-03, 04 | Nested cache round trip in `crates/stems/tests/stems/cache.rs`. CLI tests in `apps/cli/tests/cli/stems.rs` exercise a stub separator and nested render names. | Measure the actual two-pass workflow and listen below. |
| M7-05, 06 | [Analysis research](../research/beat-key-analysis.md) and generated measurements below | Annotated recordings would give a separate estimate for real music. |
| M7-07 | `analysis_runs_on_the_worker_after_decode` and `analysis_fills_the_grid_unless_manual` | Verify a manual edit survives reopening on desktop. |
| M7-08 | GUI stem tests cover transposition and all pitch classes in English and Swedish. PR #5 merged. | Check the displayed key while practising. |
| M7-09 | `apps/cli/tests/cli/analyze.rs` covers JSON, cache reuse, cached info and bar snapping on an automatic grid. | Compare playback with a snapped export. |
| M7-10 | `apps/gui/tests/gui/stems.rs` covers nested controls, presets, export and the strip snapshot. | Check keyboard access and actual audio. |
| M7-11 | [ADR 0012 §5](../adr/0012-gui-qt6.md) drops the eframe upgrade after the Qt switch. | The current deny check covers licences, bans and sources. Advisory checks remain a separate CI decision. |
| M7-12 | [Archive row 30](M7-archive.md) records 10–21 ms cancellation. CLI tests cover SIGINT, status 130 and cache cleanup. [Earlier measurements](../research/stems.md) include htdemucs_ft. | Retain these as first-pass results. |
| M7-13 | Q19 restored the [1600 × 900 screenshot](../../packaging/linux/screenshots/main.png) in the README. | Complete. |
| M7-14 | This audit and checklist | Owner sign-off and 1.1.0 release. |

## Generated analysis measurements

Run from the repository root in the development shell. The report is opt-in and needs no files or network.

```sh
cargo test -p lento-analysis --test analysis accuracy:: -- --ignored --nocapture
```

| Signal at 44.1 kHz, mono | Result |
|---|---|
| 30 s at 70, 100, 128 and 174 BPM × 3/4 and 4/4 × accent on the first or second click | Accuracy1 16/16, Accuracy2 16/16 |
| Beats and downbeats on those tracks | Mean beat F 1.0000, mean downbeat F 1.0000 |
| 16 s cadences in 12 major and 12 minor keys at −30, 0 and +30 cents | 24/24 exact at each tuning, weighted score 1.0000 each |

Accuracy1 allows 4% tempo error. Accuracy2 also accepts half, double, third or triple tempo.
Clicks begin at 0.37 s. The scorer drops events before 5 s and matches one to one within
70 ms. Downbeats use the detected phase and meter. The test requires all tempos correct
under Accuracy1, both mean F scores ≥ 0.95 and all keys exact. These clean signals do
not measure accuracy on recordings with noise, syncopation or changing tempo.

## Dependency comparison

Compared v1.0.0 with b4a0c60 using `cargo tree --locked --target all --edges normal,build
--prefix none -p lento-engine` and the same command for each other core crate.
The sets of external package names and versions were identical for types (6), dsp (29),
session (22) and engine (166). This covers default features across all targets.

## Repeating the vocal benchmark

Use a fresh benchmark cache, a licensed 60-second excerpt, installed models and GNU time
on the four-core CPU host. Warm the first pass before timing. Check that each command
succeeds and lists both vocal children. Listen to the result before switching profiles.

```sh
export OMP_NUM_THREADS=4
lento stems split clip.flac
env time -f 'default %e s, %M KiB' lento stems split clip.flac --stem vocals --force
env time -f 'fast %e s, %M KiB' lento stems split clip.flac --stem vocals --force --model UVR_MDXNET_KARA_2.onnx
```

The default profile sets overlap to 2. GNU time reports the largest process RSS in KiB,
which excludes the combined memory of concurrent processes. For a 60-second excerpt
the elapsed seconds equal seconds per audio minute.

## Exit checklist

- [ ] On the four-core VPS, repeat the [original measurements](M7.md#m7-04-measurement-vps-2026-12-21-research-doc-5)
  with cached htdemucs vocals from licensed test songs. Record model, overlap, wall seconds
  per audio minute and peak RSS for both profiles. The two earlier full-mix clips came from
  one song and took 680–715 s/min (2.6 GB) or 62–67 s/min (fast profile, 2.7 GB).
- [ ] Owner listening test on songs with overlapping voices. Follow the [stem guide](../user/stems.md).
  Solo each vocal part, mute only lead, export and compare with playback. Reopen to check cache reuse.
- [ ] Play through real audio hardware. Type `0.75`, confirm 75%, shift pitch and verify the key.
  Snap a loop to bars, compare the export, correct the grid manually, save and reopen.
- [ ] Drag a song to a Qt playlist, try the portal file chooser and verify native styles,
  dark mode and 200% scale. Run the [Orca and Accerciser checks](../research/qt-a11y-checklist.md).
- [ ] Integrate the v1.0.0 release metadata while preserving the Qt app and master flake.
  Test the Qt 6.12 bundle with an accelerated waveform on a clean desktop.
- [ ] On the release candidate, rerun `cargo xtask check` and verify CI. Check the CLI freeze
  in `apps/cli/tests/cli/freeze.rs` and legacy sessions and unknown fields in
  `crates/session/tests/store.rs`. Review transitive licences for types, dsp, session and
  engine. Their direct manifests were unchanged between v1.0.0 and b4a0c60.
- [ ] Reconcile [open rows](STATE.md) and confirm any deferrals with the owner before tagging 1.1.0.
