# T5-A3: Legal / Clean-Room and Multi-Agent Workflow

*Not legal advice. Items marked **[LEGAL REVIEW]** need a qualified human before we rely on them.*

## Part A: Legal and clean-room

### A1. Why we don't decompile
- **What the vendor publishes:** ronimusic.com shows no EULA. The home page calls the product "shareware" (Mac/Windows, plus iOS/Android apps). Hal Leonard's bundled-edition legal page has only a warranty disclaimer and "copyright © 2000-2011 Roni Music". The installer or app-store EULA probably has terms we have not seen, which typically include a ban on reverse engineering. Apple's standard EULA, which applies to the iOS app, does ban it. **[LEGAL REVIEW]**: a human, not an agent, should read the installer EULA once and record its terms in `docs/legal/upstream-terms.md`.
- **US (DMCA §1201(f)):** this exception lets you get around access controls only "for the sole purpose" of making an independently created program *interoperate* with other programs. We want feature parity, not interoperability, so it doesn't fit. Getting around the trial or registration check would also risk a §1201(a) violation. Fair-use cases for intermediate copying (*Sega v. Accolade*, *Sony v. Connectix*) can be overridden by a contract clause (*Bowers v. Baystate*, 2003).
- **EU (Directive 2009/24/EC):** Art. 6 allows decompiling only when it is "indispensable" for interoperability information that isn't otherwise available. The results may not be used to build "a program substantially similar in its expression". A competing reimplementation is the case this rules out. What *does* help us: Art. 5(3) lets a lawful user observe, study and test how a program works while running it, and Art. 8 says a contract cannot override that. *SAS Institute v. WPL* (CJEU C-406/10, 2012) held that functionality, file formats and programming languages are not protected expression.
- **Practical reasons:** the core DSP (time-stretch, pitch-shift, EQ) is already solved by better open libraries (Rubber Band, FFmpeg). Disassembly would contaminate every agent and contributor who sees it. It would also give the vendor an easy claim, and a GPL project cannot afford to fight one.

**Conclusion:** use a black-box, spec-driven clean room. Nobody on the project, human or agent, ever opens the vendor binaries.

### A2. Clean-room rules (put in CLAUDE.md and CONTRIBUTING.md)
**Allowed inputs:**
- Public marketing pages, feature lists, published manuals and help pages, app-store descriptions, and reviews or forum posts. Paraphrase these; don't copy them.
- Watching a lawfully installed trial or licensed copy from the outside: inputs in, sound and screen out, measurements such as latency, the stretch range and the EQ bands.
- Standards and specs (audio formats, MIDI, MPRIS) and our own original research.

**Forbidden inputs:**
- Vendor binaries, resource files, disassembly or decompiler output, traces taken with a debugger, `strings` dumps, and memory or network sniffing of license checks.
- Copying UI art, icons, skins, screenshots, help text, or exact menu or label wording.
- Leaked source, and any code from someone who has seen it.
- Getting around the trial limits.

**Two-team separation:**
- Only the human owner, or a designated "spec agent" with no repo write access, does black-box observation.
- They write **functional specs** in `docs/spec/`, describing behaviour in our own words, with no screenshots of vendor UI and nothing taken from vendor resources.
- Implementation agents read only `docs/spec/`, public library docs, and our own code.

**Provenance:**
- Every spec file has a `Sources:` footer with a URL, plus an access date or a note like "black-box observation, trial v3.x, 2026-11-xx".
- Every PR template has a checkbox: "No forbidden inputs used; no code copied from third parties except declared dependencies."
- Commits carry a DCO `Signed-off-by` from the human, who takes responsibility, and a `Co-Authored-By` line for the agent.

**Clean-room limits that apply to the AI agents themselves:**
- **Models can repeat code they memorized in training.** Run `scancode-toolkit` or a similar snippet matcher on releases, and `reuse lint` (SPDX headers) in CI.
- **AI-written code may not be copyrightable.** US Copyright Office guidance says purely AI-generated material is not protected by copyright. That could weaken GPL enforcement on parts written entirely by AI. **[LEGAL REVIEW]**: document how much the human edits, selects and arranges.

**File formats:** if we ever import the vendor's settings or marker files, document the format only from files *we create* with a licensed copy and inspect as data. Never use the program code. **[LEGAL REVIEW]** before shipping such an importer.

### A3. Trademark
"Amazing Slow Downer" and "Roni Music" may or may not be registered marks; treat them as if they are. **[LEGAL REVIEW]**: check USPTO, EUIPO and the Swedish office (PRV).

**Never** use either name, an abbreviation such as "ASD", or a look-alike in any of these:
- the project name
- the binary or package name
- the domain
- the logo
- app-store or Flathub keywords
- the window title
- the repo description

Also avoid "clone", "ASD-compatible", "free Amazing Slow Downer", and copying their colours or icons.

**Allowed (nominative fair use):** one factual statement in the README or docs, in plain text with no logo. For example: *"X is a free, open-source practice tool for musicians: slow down, loop and transpose recordings. It aims to cover features found in commercial tools such as Amazing Slow Downer."* Add: *"Amazing Slow Downer is a trademark of its owner. This project is not affiliated with or endorsed by Roni Music."*

Comparison tables are fine if they are accurate and can be checked. Never say the project is "better" without evidence.

Choose an original name early and search it against trademarks and Flathub/Debian package names. **[OWNER DECISION]**

### A4. License choice
**Recommendation: GPL-3.0-or-later.**

| Dependency | License | Works with GPL-3+? | Works with GPL-2.0-only? |
|---|---|---|---|
| Rubber Band | GPL-2.0-or-later (or commercial) | yes | yes |
| FFmpeg default build | LGPL-2.1+ | yes | yes |
| FFmpeg `--enable-gpl` | GPL-2+ | yes | yes |
| FFmpeg `--enable-version3` | (L)GPL-3 | yes | **no** |
| FFmpeg `--enable-nonfree` | not redistributable | **never ship** | **never ship** |
| JUCE 8 | AGPL-3.0 or commercial (JUCE 7 was GPL-3) | forces the **whole app to AGPL-3.0** | **no** |
| Qt 6 | LGPL-3/GPL | yes | **no** (LGPL-3) |
| GTK, libsndfile, SoundTouch | LGPL-2.1+ | yes | yes |
| PortAudio, miniaudio | MIT or public domain | yes | yes |
| Apache-2.0 libs (e.g. ONNX Runtime is MIT, many ML tools are Apache) | Apache-2.0 | yes | **no** |

- GPL-2.0-only would cut us off from Apache-2.0, LGPL-3 and GPL-3 code. GPL-3 also adds patent and anti-tivoization terms.
- Rubber Band's "or later" wording is what lets it work under GPL-3. Our "or-later" keeps the same flexibility going forward.
- Avoid JUCE unless the team accepts AGPL. The GUI team should prefer Qt or GTK.

**Stem separation (optional):**
- Code licenses are mostly permissive: Demucs, Open-Unmix and Spleeter are MIT.
- **The pretrained weights are the risk.** Their license terms vary, and many are trained on MUSDB18, which is licensed for non-commercial research only. Whether the dataset's terms carry over to the weights is unsettled. **[LEGAL REVIEW]**
- Don't bundle weights in the GPL release. Download them on demand into a user cache, after showing the model's license and source.
- Track each model in `docs/legal/MODELS.md` with its source URL, licence, training-data licence and SHA256.
- Prefer weights with explicit MIT or Apache licences. Never ship weights released under "research only" or other non-commercial terms.

**Distribution:**
- Ship `LICENSE` (GPL-3.0), `THIRD_PARTY_NOTICES` generated from the dependency tree, and SPDX headers on every file.
- For the AppImage/Flatpak, provide the matching source.
- MP3/AAC patents have expired, but leave codec choice to the distro builds.

## Part B: Multi-agent development workflow

### B1. Repo conventions
- **Monorepo:**
  - `core/`: real-time engine library, C++20 or Rust; Team 1/2's decision
  - `cli/`
  - `gui/`
  - `docs/spec/`: functional specs, the clean-room boundary
  - `docs/adr/`: architecture decisions
  - `docs/legal/`
  - `tests/`: unit, golden-audio, property tests
  - `tools/`: lints
- One way to build and check everything: `make check`, which runs format, lint, rt-lint, unit and golden tests. The same command runs locally and in CI.
- Conventional Commits; `main` is protected. Releases follow SemVer tags and a CHANGELOG generated from commits.

### B2. CLAUDE.md (root, plus a short one per directory)
1. Project summary, and a link to the spec index.
2. **Clean-room rules** (A2), stated as hard rules: never fetch or inspect vendor binaries; never write the forbidden names in code or UI strings.
3. Build/test commands, and "run `make check` before claiming done".
4. **Real-time rules** for anything reachable from the audio callback:
   - no heap allocation or freeing
   - no locks or mutexes (use lock-free single-producer/single-consumer queues and atomics)
   - no syscalls, I/O, logging or exceptions
   - no unbounded loops
   - Code in this path gets the `RT_SAFE` attribute (or the Rust equivalent, `#[no_alloc]` plus `assert_no_alloc`).
5. Architecture boundaries: GUI and CLI talk to `core` only through its public API, and `core` never depends on a UI toolkit.
6. Licensing: add dependencies only from the allowed-licence list. A new dependency needs an ADR and the human's approval.
7. Style, error handling, and the "don't" list:
   - no drive-by refactors
   - no editing CI or lint configs without the `human-approved` label

### B3. Task breakdown
- The human approves the milestone plan and GitHub milestones:
  - M0 skeleton and CI
  - M1 decode, playback, time-stretch via the CLI
  - M2 loops and markers
  - M3 GUI MVP
  - M4 EQ, pitch, fine-tune
  - M5 packaging
  - M6 stems, optional
- A "planner" agent turns each milestone into issues sized for **one PR, under ~400 changed lines**. Each issue has:
  - links to the spec
  - acceptance criteria written as tests
  - the files it touches
  - which issues it depends on
- Labels: `area/*`, `rt-critical`, `needs-human`, `good-first-agent`.
- Issues are claimed by assignment, so two agents never work on the same issue at once. Each agent works in its own git worktree.

### B4. Branch and PR flow
1. `agent/<issue#>-slug` branch, cut from `main`.
2. The agent writes **tests first** for the acceptance criteria, then the implementation, then runs `make check`.
3. It opens a draft PR from the template (summary, `Closes #n`, test evidence, clean-room checkbox, rt-safety checkbox), then marks it ready.
4. CI is a required gate:
   - build on Linux (GCC and Clang)
   - unit and golden-audio tests
   - ASan/UBSan, plus TSan on the engine
   - an **rt-safety lint**: a static ban-list on `RT_SAFE` functions, plus a runtime allocation/lock trap inside the callback during tests (an `LD_PRELOAD` malloc hook, or `assert_no_alloc`)
   - clang-tidy or clippy
   - `reuse lint` and a licence check of dependencies
   - a forbidden-strings grep for the vendor names
5. **Agent review:**
   - A separate reviewer agent (fresh context, not the author) runs `/code-review` against the issue and spec, and posts findings.
   - The author fixes them, with at most 2 rounds before escalating.
   - Any PR labelled `rt-critical` also gets a second reviewer focused on real-time safety and numerical correctness.
6. Squash-merge once CI passes and the review is approved.

### B5. Keeping the human in the loop
**Human approval is always required for:**
- licence or new-dependency changes
- CI, lint and CLAUDE.md edits
- public API or ADR changes
- anything touching `docs/legal/`
- release tags
- spec changes that come from black-box observation

**Routine merges:**
- Merges of `area/docs` and test-only changes can happen automatically after an agent review.
- Code merges need a human click at first. Relax this per area once the defect rate is low.

**Reporting:**
- A daily digest (generated by a scheduled agent): merged PRs, red CI, blocked issues, open `needs-human` items.
- Each week the human listens to golden-audio A/B results, because only a human can judge sound quality.

### B6. Definition of done
- Acceptance tests are written and pass; `make check` is green in CI on every required job.
- The rt-lint and runtime trap are clean, and there are no new sanitizer findings.
- Spec, user docs and CHANGELOG are updated, and CLI `--help` matches.
- Agent review is approved, and human approval is given where B5 requires it.
- Provenance checkbox is ticked, SPDX headers are present, and no new dependency was added without an ADR.
- Performance budget: no change in callback CPU over 5% on the benchmark, without a reason given.

## Sources
- https://www.ronimusic.com/ (no EULA published; "shareware")
- https://www.halleonard.com/ASD/legal.jsp (warranty disclaimer, copyright notice only)
- 17 U.S.C. §1201(f); Directive 2009/24/EC Arts. 5(3), 6, 8; CJEU C-406/10 *SAS Institute v WPL*; *Bowers v. Baystate* (Fed. Cir. 2003)
- Licence facts from my own knowledge (Rubber Band, FFmpeg configure flags, JUCE 8 AGPL); confirm against the projects' current LICENSE files.
