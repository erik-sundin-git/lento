# T1-A3: Personas, User Stories, Release Scope

## Research notes (brief)
What people say about ASD and similar tools (Transcribe!, Anytune, AudioStretch) on PianoGroove, jazzguitar.be, Banjo Hangout and TalkBass, plus reviews on AMT Lab and No Treble:
- **A/B loop plus small speed steps** is the core habit. Users name "the A/B loop interface" and step-by-step speed changes as the features they rely on most.
- **Picking up where you left off**: a recent-files list and saved loop positions let users "pick up the next day". Per-song presets for sections (intro, solo, bridge) come up often.
- **Pitch shift**, for retuned or detuned recordings and for transposing. Fine cents control matters too, e.g. old vinyl rips are often off by a few cents.
- **EQ to isolate an instrument** (users say "isolating the bass") and **karaoke / centre-channel cancel** to strip a centre-panned voice or solo.
- **Exporting a slowed clip** to WAV or MP3 so it can be played on a phone or in the car.
- **Pain points**: hard to add songs ("never figured out how to add songs in over 2 years"), DRM and streaming lock-in, and staying at the instrument instead of walking to a laptop. That last one means we need big keyboard shortcuts, MIDI/pedal control and a phone-friendly remote later on.
- Nobody on Linux has a polished native option. Today they use Audacity (not a practice player), Transcribe! (proprietary) or `mpv --af=rubberband`, which is clunky.
- No testimonials page was reachable on ronimusic.com (HTTP 404). The quotes above are from third-party forums.

## Personas

**P1: Marco, rock/blues guitarist transcribing solos (primary)**
40, has played for 20 years and learns by ear from MP3/FLAC rips and YouTube downloads. He loops 2-8 second phrases at 50-70%, nudges the loop edges by milliseconds and bumps the speed up 5% at a time until he can play it at 100%. Sometimes he tunes the track down to Eb or D standard. He needs exact loop editing, keyboard control (his hands are on the guitar), saved loops per song and fast seeking.

**P2: Aisha, jazz student**
22, at a conservatory, with weekly transcription assignments (Bird, Coltrane solos). She works at 25-50% speed and needs very high quality there (few artifacts). She uses EQ to bring out the bass for walking lines, places many markers per chorus, transposes to her horn's key and uses cents-level pitch. She would love a spectrum or note display to check pitches (v2).

**P3: Dev, drummer / bassist**
30. He wants to hear kick, snare and bass clearly. He uses low-band EQ and karaoke inversion, and later stem separation (drums only / no drums for play-along). He also wants tempo/BPM readout, beat-aligned loops and a count-in before each loop pass.

**P4: Elena, dance teacher**
45, teaches salsa and ballet classes. She is not technical. She plays whole songs at 80-90% speed for beginners and wants a playlist with a saved speed per track. She also needs large controls, a short pause and countdown between loop repetitions, and one-click export of a slowed version to play from her phone at the studio.

**P5: Sam, scripted / batch CLI user**
35, a music teacher and Linux power user who prepares practice packs for 30 students. He batch-renders a folder at 70/85/100%, cuts the loops from a marker file into separate tracks and uses the tool in shell scripts and Makefiles. He also SSHes into a headless Raspberry Pi practice box with speakers. He needs a deterministic CLI, stable flags, machine-readable output (JSON) and exit codes.

## Prioritized user stories
Priority: **M** = MVP, **1** = v1.0 (parity), **2** = v2.

| # | Pri | Story | Acceptance criteria |
|---|-----|-------|---------------------|
| S1 | M | As P1, I open a local audio file (WAV, FLAC, MP3, OGG, M4A/AAC) and play it. | Open by drag-drop, file dialog or CLI argument. Playback starts in under 1 s for a 5-minute file. A waveform overview is drawn. Unsupported formats give a clear error message. |
| S2 | M | As P1, I change speed without changing pitch. | Range 25-200% (target 20-400% for parity). Steps of 1% plus fine entry. Changing speed during playback has no audible gap. At 50% speed the pitch measures within ±5 cents of the original. |
| S3 | M | As P1, I set an A/B loop and it repeats seamlessly. | Set A/B with keys (e.g. `[` `]`), by dragging on the waveform or by typing times. The loop seam has no click (short crossfade). A loop of 50 ms or more works. |
| S4 | M | As P1, I fine-tune loop edges. | Nudge A or B by ±10 ms and ±100 ms with keys. Zoomed waveform view. Changes apply on the next pass. |
| S5 | M | As P1/P2, I shift pitch independently of speed. | ±12 semitones plus ±50 cents fine. Independent of the speed setting. Quality is acceptable up to ±5 semitones. |
| S6 | M | As P1, everything I need while playing is on the keyboard. | Play/pause, seek ±1 s and ±5 s, speed ±5%, loop on/off, set A/B, return to A. All keys can be rebound (rebinding may come in v1.0). |
| S7 | M | As P1, my settings come back when I reopen a song. | Speed, pitch and the current loop are saved per file (sidecar or DB, keyed by content hash and path) and restored when the file is opened. There is a recent-files list. |
| S8 | M | As P5, I batch-render files at a different speed and pitch from the CLI. | `asd render in.mp3 -s 70 -o out.flac` works. Output length is about 1/0.7 of the input. Exit code is non-zero on error. |
| S9 | 1 | As P2, I place named markers and jump between them. | Unlimited markers with labels. Next/previous marker keys. "Loop between marker i and i+1". |
| S10 | 1 | As P1, I store many named loops/presets per song (intro, solo 1, ...). | Each preset holds A, B, speed, pitch, EQ and karaoke settings. One click recalls a preset. Presets can be exported/imported as JSON. |
| S11 | 1 | As P1, the loop speeds up by itself after each pass ("speed trainer"). | Start %, step % per N passes, target %. Progress is shown. |
| S12 | 1 | As P2/P3, I use an EQ to bring out an instrument. | Multi-band graphic EQ (parity is about 31 bands; at least 10 is acceptable) plus presets (bass boost, guitar focus). Changes apply in real time without clicks. |
| S13 | 1 | As P3, I cancel or isolate the centre channel (karaoke). | Modes: L, R, mono, L-R (vocal cancel), centre isolate. A band-limited option keeps the bass and kick. |
| S14 | 1 | As P4, I export the processed audio (whole song or loop only). | Export to WAV, FLAC, MP3 and OGG with all effects applied. Optionally repeat the loop N times with gaps between passes. |
| S15 | 1 | As P4, I use a playlist with saved settings per track. | Add, reorder and save playlists. Each track keeps its own settings. Auto-advance can be switched on or off. |
| S16 | 1 | As P4, I get a pause and count-in between loop passes. | Gap of 0-10 s between passes. Optional click count-in at the current tempo. |
| S17 | 1 | As P1, I can practise with audio CDs and video files (audio track). | Audio extraction via FFmpeg. Video playback is a stretch goal (ASD on Mac can play video). |
| S18 | 1 | As P1, I control playback hands-free. | MIDI CC/note mapping and HID foot-pedal (sent as key events). Global media keys / MPRIS on Linux. |
| S19 | 1 | As P5, I use a headless practice player in the terminal (TUI). | Same transport, speed and loop keys as the GUI. Runs over SSH. Shows a waveform/progress bar. |
| S20 | 2 | As P3, I mute or solo stems (drums, bass, vocals, other). | Offline separation with Demucs/HTDemucs (or ONNX), run in a background job and cached per file. A mixer has mute/solo/volume per stem. Works without a GPU (show estimated time). |
| S21 | 2 | As P3, I see BPM, beats and downbeats, and loops snap to bars. | Beat tracking with tempo shown as original BPM × speed. "Loop 4 bars from here". A metronome is overlaid. |
| S22 | 2 | As P2, I see chord labels and a pitch/spectrum display. | Chord timeline (major/minor/7th at minimum). Piano-roll/spectrogram view with note names. "Sustain" mode freezes the sound at the cursor. |
| S23 | 2 | As P1, I can import from YouTube or yt-dlp URLs (user's responsibility) and from mobile devices. | A plugin hook calls an external downloader. No bundled DRM circumvention. |
| S24 | 2 | As any user, I sync songs, loops and markers between machines or to a phone or web companion. | Settings stored in a portable library format (JSON/SQLite). Optional sync folder. |

## Release breakdown

**MVP: "worth using every day for transcription"** (S1-S8)
- Local file decoding, real-time time-stretch and pitch shift (Rubber Band or a similar library), and a waveform with zoom.
- One A/B loop with ms-level nudging, keyboard-driven transport, and per-file state saved and restored automatically.
- A minimal GUI and a CLI with `play` (basic) and `render`.
- Out of scope for MVP: EQ, karaoke, markers, playlists, export of loop-only repeats, MIDI.
- Exit test: Marco can learn a solo end-to-end without needing any other tool.

**v1.0: parity with ASD desktop** (S9-S19)
- Markers and multiple loop presets per song, the speed trainer, graphic EQ and karaoke modes.
- Export (full song or loop, all formats), playlists, gap and count-in between passes.
- Video and CD audio input, MIDI/pedal/MPRIS control, the full CLI including TUI and JSON output, and i18n-ready UI strings.
- Packaging: Flatpak, AppImage and .deb. Portable code so Windows and macOS builds are possible later.

**v2: beyond parity** (S20-S24)
- Stem separation (Demucs, offline, cached), beat/downbeat and BPM detection with bar-snapped loops.
- Chord recognition (e.g. a chord model from Essentia or madmom-like approaches), spectrogram/note view and sustain/freeze.
- Optional downloader plugin hook, library sync, and a phone remote (web UI on the LAN, which fixes the "turn away to the laptop" problem).
- Possibly a plugin API for effects.

## CLI use cases (P5 focus)
The command name is a placeholder (`asd`). The CLI is a thin layer over the same engine as the GUI, so results are identical.

1. **Batch slow-down**
   `asd render *.mp3 --speed 70 --outdir slow70/ --format flac`
   Parallel jobs with `-j`. Output name template, e.g. `{stem}_{speed}.flac`.
2. **Several speeds at once (practice ladder)**
   `asd render song.flac --speed 60,70,85,100 -o '{stem}-{speed}.mp3'`
3. **Render a loop section to a file**
   `asd render song.mp3 --from 1:23.450 --to 1:31.200 --speed 65 --repeat 8 --gap 2s --count-in 1bar -o solo-drill.wav`
4. **Render by marker or preset name** (uses the saved sidecar)
   `asd render song.mp3 --preset "solo 1" -o solo1.wav`
   `asd split song.mp3 --markers` cuts the song into one file per marker region.
5. **Pitch and tuning**
   `asd render song.mp3 --pitch -1 --cents +12 -o eb-tuned.flac`, e.g. to retune an old recording or play in Eb.
6. **Effects chain**
   `--eq bass-boost`, `--eq "60:+6,250:-3"`, `--karaoke cancel|isolate|left|right|mono`. Later, `--stems drums=0,bass=1` (v2).
7. **Headless terminal practice player (TUI)**
   `asd play song.mp3 --speed 70 --loop 1:23.4-1:31.2`
   Key shortcuts: Space play/pause, `[` `]` set A/B, `,` `.` nudge, `-` `+` speed, `<` `>` pitch, `m` add marker, `1..9` recall presets.
   `--no-tui` gives plain playback. It runs over SSH and on a Raspberry Pi with ALSA/PipeWire.
8. **Scriptable control**
   `asd play --ipc /run/user/1000/asd.sock`, controlled with a JSON-RPC command set (like mpv's IPC). MPRIS gives desktop and remote integration.
9. **Inspect / analyze**
   `asd info song.mp3 --json` reports duration, format, sample rate, saved loops and markers.
   `asd analyze --bpm --beats --chords --json` (v2).
10. **Presets in and out**
    `asd presets export song.mp3 > song.asd.json`, then `asd presets import`, so teachers can hand out loop packs with their files.
11. **Pipes**
    `asd render - --speed 80 < in.wav > out.wav`, which lets it sit in a pipeline with sox or ffmpeg.

CLI requirements:
- Stable flags and semver for the CLI surface, plus `--dry-run`.
- Exit codes: 0 OK, 1 usage, 2 I/O, 3 decode.
- Progress goes to stderr; `--quiet` and `--json` are available.
- Output is deterministic: the same input and flags give byte-identical WAV.
- Time can be given as `ss.sss`, `mm:ss.sss`, or a bar number once beat tracking exists.

## Open questions for other teams
- Which stretch engine? Rubber Band (GPL) is the obvious choice. The R3 "fine" engine gives the best quality at 25-50%, which matters for P2.
- Per-file state: a sidecar file next to the audio, or a central DB? Recommendation: a central DB plus optional `.asd.json` export.
- Should the GUI toolkit support a touch-friendly layout later (P4 and the phone remote)?
