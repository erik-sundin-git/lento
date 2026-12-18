<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# ADR 0011: Lead and backing vocals as nested stems through an external backend

- Status: Proposed (leader, 2026-12-18). Needs the owner's approval (ADR).
- Date: 2026-12-18

## Context

M7 adds lead vs. backing vocals so a musician can mute or solo the lead vocal (`PLAN.md` M7+,
`docs/milestones/M7.md`). Owner decisions 2026-12-18: D1 = an external backend first, a built-in
model only once one with a clear redistributable licence exists; D2 = a second pass over the
cached `vocals` stem. Research M7-01 (`docs/research/vocals-lead-backing.md`): the best open
models are RoFormer "karaoke" checkpoints run by `audio-separator` (MIT tool, MIT architecture
code); **no karaoke weights state a licence** (some UVR weights carry conflicting MIT / CC-BY-NC
statements), so none can be shipped or downloaded by Lento. The owner decided not to contact
model authors (2026-12-18); an own model is parked in `PLAN.md` M8+.

M5 already has external backends (`crates/stems/src/external.rs`: the user's `demucs` or
`audio-separator` CLI), the `StemSeparator` trait, `SeparationJob` and the FLAC `StemCache`,
and a rule that nothing hard-codes four stems (`PLAN.md` M5, owner 2026-12-03).

## Decision

1. **Nested stems.** A stem may be split again. Its children are named `<parent>/<child>`
   (`vocals/lead`, `vocals/backing`). The mixer, session mix presets, `--stems` and the GUI
   treat a nested stem like any other named stem. When a parent has children in the active mix,
   the parent itself is not summed (no double vocals); muting the parent mutes its children.
2. **Second pass on the cached parent.** The lead/backing job reads the cached `vocals` stem
   (16-bit FLAC from M5), not the full mix, and writes its children to the same song's cache.
   Cache key: song `fast_id` + parent model id + parent stem name + child model id + profile
   version. Deleting or re-splitting the parent invalidates its children.
3. **External backend only (D1).** A new `audio-separator` profile "lead/backing" runs the
   user's installed tool on the parent stem written to a temp WAV, with the user-chosen model
   (`-m <filename>`). Lento never downloads, bundles or names a download URL for these weights.
   Default model filename (pre-filled, user-changeable):
   `mel_band_roformer_karaoke_aufr33_viperx_sdr_10.1956.ckpt`, confirmed or replaced after the
   vps measurement (research §5) before M7-04 merges.
4. **Stem-name mapping per model**, from the model's YAML `training.instruments`, never by output
   order: a small table maps each supported model's names to `lead` / `backing`; an unknown model
   needs an explicit mapping in the config (`[stems.models."<filename>"] lead = "...",
   backing = "..."`), else the job fails with a clear message.
5. **Licence handling.** When this profile is selected, the GUI and `lento stems` show the model
   filename and a note: "installed by you through audio-separator; its licence is not checked by
   Lento". `docs/legal/MODELS.md` gets a separate table "External models (user installs; not
   downloaded or redistributed by Lento)" with the research's rows (owner-reserved edit, with
   this ADR's approval).
6. **Same job model as M5:** background thread, progress (parsed from the tool's stderr, else
   indeterminate), cancel (kills the child process), results cached as FLAC; no real-time code
   changes (stems are mixed before the one stretcher, as in M5).

## Alternatives

| Option | For | Against |
|---|---|---|
| Built-in ONNX karaoke model now | one-click, like htdemucs | no model with a usable licence; `UVR_MDXNET_KARA_2` (the only ready ONNX one) has conflicting licence statements and is 2–3 dB worse |
| Run the karaoke model on the full mix (not the vocals stem) | slightly better lead SDR (0.2–1 dB) | a second, separate vocal estimate that disagrees with the cached `vocals` stem; more CPU; children would not sum to their parent |
| Fixed 5-stem layout (vocals split into two fixed stems) | simpler mixer | breaks the "no hard-coded stem count" rule; no path to further nested splits (e.g. guitar/piano later) |
| Train our own model | full licence control | data and GPU cost; parked in M8+ (owner) |

## Consequences

- `crates/stems`: stem names become paths; the cache layout gains a child level; `StemCache`
  lists children; the fake separator gains a nested mode for tests (M7-03).
- Session format v1 stays frozen: nested names are just new stem-name strings in existing mix
  fields (additive).
- RAM: children add two 16-bit stereo tracks per song (about +50 % of the M5 four-stem RAM);
  measured in M7-04.
- Quality caveat documented in the user guide: lead separates well; backing vocals are weaker
  (about 5 dB SDR in the research's benchmark) and dense harmonies are imperfect.
- Users without `audio-separator` see the profile with an install hint, as for the M5 external
  backends; the built-in four-stem path is unchanged.
