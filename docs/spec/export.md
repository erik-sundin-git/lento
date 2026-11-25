# Export

Export (render) writes the processed audio to a file, offline and faster than real time. The CLI entry points are in [cli.md](cli.md); the GUI dialog is in [gui.md](gui.md).

## Core

### SPEC-EXP-001 [MVP] Render matches playback
Export runs the same processing chain as live playback (`SPEC-DSP-001`) with the same settings.
- AC1: a render and a capture of live playback on the null audio backend, with identical settings, match within −60 dBFS residual after alignment.
- AC2: the output contains no stretcher start-up latency or silence: its first sample corresponds to the start of the range.
- AC3: whole-song output length is `round(N × 100 / speed)` frames ±1 ms, for an input of N frames.
- AC4: rendering a 5-minute song at 70% takes less than 15 s on a 4-core 2020-era x86 laptop in `best` quality.

### SPEC-EXP-002 [MVP] Deterministic output
- AC1: the same input, settings and program version give byte-identical WAV and FLAC files (no timestamps or random dither seeds in the data; the dither seed is fixed).
- AC2: rendering uses no audio device and works headless.

### SPEC-EXP-003 [MVP] What is exported
- AC1: speed, pitch, quality mode and bypass apply. The limiter applies. [v1] Balance, channel mode and EQ apply as well.
- AC2: the loop crossfade, pre-roll, gap and count-in apply only in loop export (`SPEC-EXP-021`).
- AC3: the exported file is always stereo, unless the song is mono and no stereo effect is active, in which case it is mono.

### SPEC-EXP-004 [v1] Volume in export
Volume is not applied to exports by default. The setting "apply volume to export" (CLI: `--gain DB` gives an explicit gain instead) changes this.

## Formats

### SPEC-EXP-010 [MVP] WAV and FLAC
- AC1: WAV with 16-bit, 24-bit or 32-bit float samples; default 16-bit.
- AC2: FLAC with 16 or 24 bits; default 16-bit, compression level 5.
- AC3: reducing to 16 or 24 bits applies TPDF dither by default; `none` turns it off.
- AC4: the output sample rate defaults to the source rate; a different rate (44.1, 48, 88.2, 96 kHz) can be chosen and is converted with high-quality resampling.
- AC5: the format is taken from the output file extension unless given explicitly. An unknown extension without an explicit format is an error.

### SPEC-EXP-011 [v1] Compressed formats
- AC1: Ogg Vorbis (quality 0–10, default 6).
- AC2: Opus (bitrate 32–256 kbit/s, default 128 kbit/s; output is resampled to 48 kHz).
- AC3: MP3 via an optional build feature (VBR quality 0–9, default 2, or CBR 128–320 kbit/s). Without the feature, asking for MP3 gives a clear error naming the feature.
- AC4: no AAC encoder is shipped.

### SPEC-EXP-012 [MVP] Tags
- AC1: title, artist, album and track number are copied from the source when the output format supports tags (FLAC, [v1] Ogg, Opus, MP3; WAV with a LIST/INFO chunk).
- AC2: the title gets a suffix describing the changes, e.g. `Solo (75.0%, −2 st +15 c)`; nothing is added when speed and pitch are neutral.
- AC3: tag copying can be turned off (`--tags none`).

## Range and loop export

### SPEC-EXP-020 [MVP] Range export
- AC1: export a range `[from, to]` in source time instead of the whole song (any time syntax, including `@marker`).
- AC2: output length is `round((to − from) × rate × 100 / speed)` frames ±1 ms.
- AC3: the range starts and ends with a 5 ms fade so the cut does not click.

### SPEC-EXP-021 [v1] Loop export with repeats
- AC1: export the loop (A-B) repeated N times (1–999), with the same crossfaded wrap as playback (`SPEC-LOOP-002`).
- AC2: the gap between passes and the count-in (`SPEC-LOOP-011`, `-012`) are included when set; the pre-roll is included before the first pass.
- AC3: output length = max(pre-roll, count-in) + N × loop length + (N − 1) × gap, with loop, pre-roll and beat lengths scaled by `100 / speed` (±1 ms). The pre-roll plays under the count-in clicks (the last click falls one beat before A, `SPEC-LOOP-012`), so a count-in adds only what is longer than the pre-roll.
- AC4: with the speed trainer set up, "export as trainer" renders each pass at the trainer's speed for that pass, up to and including the passes at the target speed (count set by the user, default 2 at target).

### SPEC-EXP-022 [v1] Fades and normalisation
- AC1: fade-in and fade-out lengths of 0–30 s.
- AC2: optional peak normalisation to a chosen level (default −1 dBFS), done after the limiter as a second pass.

### SPEC-EXP-023 [v1] Split by markers
Export one file per marker region (marker i to marker i+1; the last region runs to the song end; audio before the first marker is a region of its own if longer than 1 s). File names come from the name template with `{marker}` set to the marker label.

## Batch

### SPEC-EXP-030 [v1] Batch export
- AC1: export many files with the same settings, from the CLI (`lento batch`) or [v1] the GUI's playlist menu.
- AC2: up to N files are processed in parallel (default: number of CPU cores).
- AC3: one failing file does not stop the batch; the summary lists the failures and the CLI exits with code 8.
- AC4: by default each file's own session supplies loops and markers referenced by name; settings given for the batch override session values.
- AC5: several speeds in one run (`--speed 60,70,85,100`) produce one output per speed.

### SPEC-EXP-031 [MVP] Output names and overwriting
- AC1: a name template with the fields `{stem}` (input name without extension), `{ext}`, `{speed}` (e.g. `75`), `{pitch}` (e.g. `-2st+15c`, empty when 0), `{marker}`, `{loop}` and `{n}` (index).
- AC2: an existing output file is never overwritten unless the user confirms (GUI) or passes `-y` (CLI). Without `-y`, the CLI exits with code 5.
- AC3: an output path equal to the input path is always refused.
- AC4: output is written to a temporary file and renamed when complete; a cancelled or failed export leaves no partial file.

## Progress and cancellation

### SPEC-EXP-040 [MVP] Progress and cancel
- AC1: export reports progress (percentage per file) at least once per second.
- AC2: export can be cancelled; cancelling stops within 1 s.
- AC3: [v1] in the GUI, export runs in the background while playback continues without dropouts.

Sources: `docs/research/t2-a2-io-pipeline.md` (offline render, encoders), `docs/research/t4-a2-cli.md` (§3, §4), `docs/research/t1-a1-feature-inventory.md` (§6), `docs/research/t1-a3-stories-scope.md` (S8, S14, CLI use cases), `docs/research/t5-a2-packaging.md` (no AAC encoder), `PLAN.md` (M1, M4).
