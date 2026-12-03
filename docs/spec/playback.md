# Playback

Loading, transport, speed, pitch, quality modes, volume, balance and channel modes. Conventions (source time, speed, pitch, tolerances) are in [README.md](README.md).

## Loading

### SPEC-PLAY-001 [MVP] Open a local audio file
The program opens a local file given as a CLI argument, through a file dialog, or by drag-and-drop onto the GUI window.
- AC1: WAV (PCM 16/24-bit, 32-bit float), FLAC (up to 24-bit/192 kHz), MP3 (CBR and VBR), Ogg Vorbis and M4A/AAC-LC open and play.
- AC2: [v1] Opus, AIFF, ALAC, and the audio track of MP4/MKV/WebM/MOV video files open (the audio track of video files through Symphonia, ADR 0002/0007; HE-AAC and WMA give a clear "needs FFmpeg" error until an FFmpeg feature exists).
- AC3: playback can start less than 1 s after the open request for a 5-minute 44.1 kHz stereo MP3 (decoding continues in the background).
- AC4: an unsupported, missing or corrupt file gives one clear error naming the file and the reason. The previously loaded song keeps playing.
- AC5: files shorter than 250 ms are rejected with an error.
- AC6: mono files play to both ears. Files with more than two channels are downmixed to stereo (front left/right plus centre at −3 dB to each side).
- AC7: opening a new file while one is loading cancels the earlier load.

### SPEC-PLAY-002 [MVP] Sample-accurate time base
Decoded audio starts at the first real sample of the song: the format's encoder delay (priming samples) is removed, and trailing padding is removed where the format declares it.
- AC1: the same test song encoded as WAV, FLAC, MP3, Ogg Vorbis and M4A, with a click at a known sample, reports that click at the same source time within ±1 ms in every format.
- AC2: a seek to time `t` makes the next audible sample the one at `t` (±1 ms), not the start of a packet.

### SPEC-PLAY-003 [MVP] Song information
After loading, the program reports duration, sample rate, channel count, format/codec, and title and artist from the tags when present. The window title (GUI) or header (TUI) shows the title or, without tags, the file name.

## Transport

### SPEC-PLAY-010 [MVP] Play, pause, stop
- AC1: play starts at the playhead; pause holds the playhead where it is; play after pause resumes from that exact point (±1 ms).
- AC2: stop pauses and moves the playhead to the *last start point*: the position where the most recent play began (or loop A when the loop is on).
- AC3: [v1] *rewind on stop*: a setting of 0–99 s moves the playhead back that far on stop instead of to the last start point.
- AC4: when the song reaches its end with the loop off, playback stops and the playhead stays at the end. [v1] With a playlist and auto-advance on, the next track loads and plays.
- AC5: play, pause and seek fade in or out over ≤ 10 ms so they never click.

### SPEC-PLAY-011 [MVP] Seek
- AC1: seek to an absolute time (any time syntax), or relative by ±2 s and ±10 s (GUI defaults; see `gui.md`).
- AC2: seeking during playback continues playback from the new point with no gap longer than 50 ms.
- AC3: "play from last start point" returns to where the last play began and plays.
- AC4: seeking past the end clamps to the end; before the start, to 0.

### SPEC-PLAY-012 [MVP] Position reporting
The engine reports the playhead position (source time) at least 30 times per second while playing.
- AC1: the reported position is what the listener hears now, compensated for stretcher and output latency, within ±20 ms (manual check with a loopback test).
- AC2: the user can add a manual output offset of −500…+500 ms (for Bluetooth headphones).

## Speed

### SPEC-PLAY-020 [MVP] Change speed without changing pitch
- AC1: range 20.0%–200.0%, resolution 0.1%. Values outside are clamped and the clamped value is reported back.
- AC2: a 440 Hz sine played at 50% and at 150% measures 440 Hz ±3 cents.
- AC3: a change during playback becomes audible within 250 ms, with no dropout or click.
- AC4: steps: ±5 and ±1 percentage points, plus "reset to 100%". Typed entry accepts `75`, `75%`, `0.75` and `0.75x` (a plain number below 5 is a ratio, otherwise a percentage).
- AC5: the GUI speed slider is logarithmic: 100% sits in the middle, and 50% and 200% are equally far from it.
- AC6: [v1] speed preset keys toggle between a preset (50%, 75%) and 100%.

### SPEC-PLAY-021 [MVP] Neutral settings are transparent
At speed 100.0% and pitch 0 st 0 c, with all effects neutral, the output matches the input.
- AC1: a null test (output minus latency-aligned input) leaves a residual below −90 dBFS when no sample-rate conversion is needed.
- AC2: changing from or to the neutral state during playback does not click.

## Pitch

### SPEC-PLAY-030 [MVP] Shift pitch independently of speed
- AC1: semitones −12…+12 (whole steps) and cents −50…+50, set separately.
- AC2: a 440 Hz sine with +3 st measures 523.25 Hz ±3 cents, at both 100% and 60% speed, and the duration is set by speed alone.
- AC3: steps: ±1 semitone and ±5 cents; "reset pitch" sets both to 0.
- AC4: a combined value (CLI `-2st+15c`, or a fractional `-1.85`) is normalised to total cents `T`, then semitones = `T / 100` rounded half toward zero, cents = `T − 100 × semitones`. Example: `-1.85` → −2 st +15 c; `+50c` stays 0 st +50 c. Totals beyond ±1250 cents are clamped.
- AC5: [v1] the pitch toggle switches between 0 and the last non-zero pitch.
- AC6: [v1] *formant preservation* option for vocal material, on by default (owner, 2026-12-03).

## Quality modes

### SPEC-PLAY-040 [MVP] Stretch quality
Two quality modes trade sound quality against CPU and response time (owner decision 2026-11-09, ADR 0001):
- `best` (default): highest quality, for slow solos and dense mixes.
- `fast`: lowest CPU and latency, for weak machines.

Criteria:
- AC1: the mode can be changed during playback. The switch crossfades and does not move the playhead by more than 20 ms.
- AC2: while the user drags the speed or pitch control, the engine MAY use `fast` and returns to the chosen mode within 500 ms after release.
- AC3: *(manual)* `best` at 50% speed has no audible warble on a sustained guitar note.

### SPEC-PLAY-041 [MVP] Process bypass
Bypass plays the song unprocessed (100%, no pitch, no EQ) while keeping the loop, the position and all stored settings. Turning bypass off restores the settings.
- AC1: with bypass on, a render of the loop passes the null test of `SPEC-PLAY-021` whatever speed, pitch and EQ are set.
- AC2: toggling bypass changes no stored setting and does not click.

### SPEC-PLAY-042 [v1] Mono processing
An option processes a single mono channel (L+R)/2, to save CPU. The stereo image is lost; the output goes to both ears.

## Volume, balance, channel modes

### SPEC-PLAY-050 [MVP] Volume
- AC1: MVP range −∞ (mute) to 0 dB, default 0 dB, 0.5 dB steps, with a dB-tapered control. [v1] Range extends to +12 dB (relies on the limiter, `SPEC-DSP-030`).
- AC2: changes are smoothed over about 20 ms: no zipper noise or clicks.
- AC3: volume does not affect exported files unless the user turns on "apply volume to export" (`SPEC-EXP-004`).

### SPEC-PLAY-051 [v1] Balance (channel blend)
Balance `b` runs from −100 (left channel only) through 0 (normal stereo) to +100 (right channel only). The result always goes to both ears.
- AC1: with `M_L = [[1,0],[1,0]]` and `M_R = [[0,1],[0,1]]`, the output matrix is `(1−|b|/100)·I + (|b|/100)·M_side`, where `M_side` is `M_L` for b < 0 and `M_R` for b > 0.
- AC2: b = −100 on a file with a sine only in R gives silence (below −90 dBFS).

### SPEC-PLAY-052 [v1] Channel modes
Modes, as 2×2 matrices `[Lout;Rout] = M·[L;R]`:
- `stereo`: identity.
- `left`: L to both ears.
- `right`: R to both ears.
- `mono`: (L+R)/2 to both ears (−6 dB sum). A setting MAY use −3 dB instead.
- `swap`: L and R exchanged.
- `invert`: the R channel's polarity is inverted.

Criteria:
- AC1: each mode matches its matrix within 0.01 dB on test signals.
- AC2: mode changes crossfade over about 10 ms.
- AC3: `left`, `right` and `mono` let the stretcher process one channel (CPU saving; not observable except in the CPU meter).

Sources: `docs/research/t1-a1-feature-inventory.md` (§1, §2, §4), `docs/research/t1-a3-stories-scope.md` (S1, S2, S5, S6), `docs/research/t2-a1-timestretch.md`, `docs/research/t2-a2-io-pipeline.md`, `docs/research/t2-a3-dsp-chain.md` (§4), `docs/research/t3-a2-architecture.md` (§2), `PLAN.md` (§2, M1, M3).
