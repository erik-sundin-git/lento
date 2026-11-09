# T1-A2: Competitive and Open-Source Landscape

Author: Team 1, agent 2. Status: draft. Facts come from recall plus light web checks (Nov 2026). Version numbers and maintenance status should be re-checked before anything is published.

## 1. Commercial competitors

| Product | Platforms | Key features | Worth copying | Gaps / weaknesses |
|---|---|---|---|---|
| **Amazing Slow Downer** (reference) | Win/mac/iOS/Android | 20-400% speed, +/-36 semitone pitch, fine-tune in cents, A-B loop, markers, 4-band EQ, karaoke (center cancel), export | Simple single-window layout, big speed and pitch controls, loop-with-pause | Dated UI, no waveform on desktop (only a basic one in recent builds), weak marker workflow, no Linux build |
| **Transcribe!** (Seventh String) | Win/mac/**Linux (native, paid)** | Waveform plus spectrum and note-guess piano, section/measure/beat markers, hierarchical loops, EQ, karaoke, video sync, keyboard-driven | **Note-guess spectrum display**, beat/bar markers you tap in, "play previous N seconds", well-thought-out keyboard shortcuts, text annotations | Proprietary, old-fashioned UI, quality stretching costs CPU, steep learning curve. The only serious native Linux option today. |
| **Capo** (SuperMegaUltraGroovy) | mac/iOS | Auto chord detection, tabs/MIDI from audio, spectrogram, beat-aligned loops, "Isolate" stem features | Chord lane above waveform, loops that snap to beats, clean modern look | Apple only, subscription-ish pricing, chord detection is often wrong |
| **Anytune** | mac/iOS | Stretch with "Fine Tune", step-wise practice (auto speed-up per loop, "Step It Up"), marks, lyrics, AirTurn foot pedals | **Progressive tempo trainer** (loop N times, then +X%), foot pedal support, per-song saved settings | Apple only, in-app purchase tiers |
| **Riffstation** (discontinued ~2017, bought by Gibson) | Win/mac/Android | Chord detection, "Virtual Capo", guitar/bass isolation, scrolling chord timeline | Chord timeline, instrument-isolation slider | Discontinued. It shows the risk of a closed tool disappearing, which helps the case for open source. |
| **Moises** | Web/mobile/desktop | AI stem separation (vocals/drums/bass/guitar/piano), chord and beat detection, smart metronome, key/tempo changes, cloud | **Stem mixer with solo/mute per stem**, auto beat grid, count-in metronome | Cloud/subscription, privacy concerns, needs internet, lossy |
| **Song Surgeon** | Windows | Slow-down, key change, loop, "instrument reduction", tempo map that follows a live drummer's drift, video | Variable tempo map (handles songs that speed up) | Windows only, dated, paid |
| Others: Chordify (web, chords), Audipo / Music Speed Changer (Android), BestPractice (Windows freeware, SoundTouch based) | | | Audipo's quick marker bar | Mobile only / abandoned |

## 2. Open-source and Linux options today

| Project | Stack / license | What it does | Gaps |
|---|---|---|---|
| **PlayIt Slowly** (jwagner/playitslowly) | Python, GTK3 (PyGObject), GStreamer, Rubber Band plugin (falls back to SoundTouch `pitch` element); GPLv3 | Speed, pitch (semitones plus cents), A-B loop, export, remembers per-file settings. On Flathub (ch.x29a.playitslowly). | Last release 1.5.1, about 2016-2017 (one listing says 2022). The linuxaudio.org wiki calls it unmaintained and says it "will likely not work on modern distributions". No waveform, no markers, no EQ, no CLI, GStreamer rubberband plugin is fragile. |
| **SlowPlay** (aFunkyBass/slowplay) | Python, GStreamer, PyInstaller binaries; open source (check license) | Independent speed/pitch, loop, export, aimed at transcription students | Small one-person project, no waveform editing depth, Python packaging weight |
| **Audacity** | C++, wxWidgets; GPLv2+/GPLv3 | Change Tempo / Change Pitch effects (SBSMS high-quality option), realtime "Play-at-Speed" (changes pitch too). Audacity 3.x added clip stretching. | It's an editor, not a practice player: realtime pitch-preserving slowdown with looping is clunky. Too heavy for this job. |
| **Rubber Band** (CLI + library) | C++; GPLv2+ (commercial license available) | Best-in-class stretch/pitch. R3 "finer" engine since v3. CLI `rubberband -t/-T/-p`. Realtime API. | Library, not an app |
| **mpv** | C; GPLv2+/LGPL | `--speed` with `scaletempo2` (default, good quality), `af=rubberband` filter, A-B loop (`l` key), Lua scripting | No GUI for pitch/EQ/markers. Pitch shifting needs filter strings. Good proof that scaletempo2 is enough for speed-only use. |
| **SoX** | C; GPL/LGPL | `tempo`, `pitch`, `speed`, EQ, offline batch | Offline only, WSOLA quality is mediocre |
| **Sonic Visualiser** | C++/Qt; GPLv2+ | Analysis (spectrogram, Vamp plugins: chords via Chordino, beats via QM/BeatRoot), Rubber Band time-stretched playback | Analysis tool. Looping and practice workflow is poor. Shows the Vamp plugins can be reused. |
| **Mixxx** | C++/Qt; GPLv2+ | DJ app: keylock using Rubber Band/SoundTouch, loops, beat grids, key detection | DJ-centric UI, but proves the Qt + Rubber Band realtime path works on Linux |
| **SoundTouch** | C++; LGPLv2.1 | WSOLA tempo/pitch library | Lower quality than Rubber Band, but fast and LGPL |
| **Signalsmith Stretch** | C++ header-only; MIT | Modern good-quality pitch/time library | Newer, smaller user base. A permissive alternative engine. |
| **Demucs / Spleeter / open-unmix** | Python/PyTorch; MIT | Stem separation (vocal, drums, bass, other) | Heavy models. Best offered as an optional plugin. |
| Others: Ardour (varispeed), QMPlay2, VLC (speed with scaletempo, no pitch UI), PaulStretch (extreme stretch only), Transcribe! for Linux (proprietary) | | | |

**Bottom line:** Linux users can choose between an unmaintained GTK3 app (PlayIt Slowly), a paid proprietary app (Transcribe!), a heavy editor (Audacity), or command-line tools (mpv, sox, rubberband). No maintained, modern, native, FOSS practice player combines a waveform, markers, EQ, stems and a CLI.

## 3. UX ideas worth copying (prioritized)

1. Waveform with drag-to-select A-B loop and draggable loop edges (Transcribe!, Capo).
2. Named markers and sections, with jump-to-marker keys 1-9 (Transcribe!, Audipo).
3. Progressive tempo trainer: start at 60%, add +5% every N loops up to a target (Anytune "Step It Up").
4. Loop pre-roll / count-in and a gap between repeats (ASD, Moises).
5. Per-file saved session (speed, pitch, loops, markers) in a sidecar file (PlayIt Slowly does a basic version of this).
6. "Rewind 2 s and replay" plus a full keyboard-first workflow (Transcribe!).
7. Spectrum / note-guess view for transcription (Transcribe!), possibly later.
8. Stem/karaoke mixer: simple center-channel cancel first, then optional AI stems (ASD, Moises).
9. Foot-pedal and MIDI control (Anytune). On Linux this is easy because pedals act as keyboards or MIDI devices.
10. Beat grid with loops that snap to bars (Capo, Mixxx). Optional, via aubio or Vamp.

## 4. Differentiators for a better Linux app

1. **Native, maintained and packaged.** Flatpak on Flathub plus distro packages. Wayland, PipeWire, JACK and PulseAudio all work. No Wine, no dead GStreamer plugins.
2. **A real practice workflow, not just a player.** Waveform, A-B loops, named markers and sections, loop pre-roll and gap, and the progressive tempo trainer. No FOSS app has all of these together today.
3. **A first-class CLI that shares the GUI's engine.** Offline render (`asd render in.flac --speed 0.75 --pitch -2 --loop 1:02-1:30 -o out.wav`), batch jobs, and a headless/TUI player mode. The CLI should read the same session files as the GUI. No competitor offers this.
4. **Top-quality realtime stretching with a choice of engine.** Rubber Band R3 by default, with a lighter engine (Rubber Band R2, SoundTouch or Signalsmith) for low-end hardware. Changing speed and pitch should glide smoothly with no clicks.
5. **Portable session sidecar files** (JSON or TOML) for loops, markers and settings, with practice-log stats such as time spent and tempo progress per section. Easy to share with a teacher.
6. **Keyboard-first, plus MIDI and foot pedals**, with remappable shortcuts. Musicians' hands are busy.
7. **Optional local AI features.** Stem separation (Demucs/ONNX) and beat/chord hints (aubio, Vamp/Chordino), run fully offline, unlike cloud-only Moises.
8. **Video support** (lessons, YouTube downloads via the user's own yt-dlp), slowed in sync. Transcribe! and Song Surgeon do this; Linux FOSS tools do not.
9. **Free and open, so it can't vanish** (Riffstation lesson). Plugin-friendly and scriptable (Lua or D-Bus/MPRIS).

## 5. Fork or reuse?

**Fork PlayIt Slowly? No.** The codebase is small (about 1-2k lines of Python), GTK3, built around GStreamer, and unmaintained. Its value is mostly that it chains GStreamer's `rubberband`/`pitch` elements together. A GStreamer pipeline makes sample-accurate looping, crossfaded loop points, waveform data and a CLI with the same behavior awkward. We would end up rewriting almost all of it, and inheriting GPLv3 gives us nothing we don't already plan to have. It is still useful as a reference for features and for its settings-per-file idea.

**Fork SlowPlay, Mixxx, Sonic Visualiser or Audacity? No.** SlowPlay has the same limits as PlayIt Slowly. The other three are huge codebases with a different purpose.

**Reuse heavily at the library level. Yes.** This is the recommendation:
- **Stretch/pitch:** librubberband (GPLv2+, R3 engine), with SoundTouch (LGPL) or Signalsmith Stretch (MIT) behind an engine interface.
- **Decoding:** FFmpeg's libav* (handles audio and video in one place), or libsndfile plus minimp3/dr_libs for a lighter build.
- **Audio output:** PipeWire native, or a portable layer (miniaudio, PortAudio, RtAudio or cpal).
- **Analysis (optional):** aubio (GPL) for beat/onset detection, Vamp plugins, and Demucs through ONNX Runtime for stems.
- **Reference implementations to study, not copy:** mpv's scaletempo2 and A-B loop logic, Mixxx's realtime Rubber Band integration, and Audacity's waveform display.

**Recommended architecture:** a fresh codebase with one portable core library (engine, transport, loop/marker model, session I/O, offline render) used by two front ends, a GUI and a CLI. Two good stack choices:
- **C++ / Qt 6 (QML or Widgets):** native fit with Rubber Band, FFmpeg and Mixxx-style code, a strong Linux and cross-platform story, GPL-compatible.
- **Rust (cpal + rubberband bindings or Signalsmith port, symphonia/ffmpeg) with a GTK4/libadwaita or egui/Slint front end:** safer, modern, and the CLI is easy to build.

Either one beats forking. Team 3 (architecture) should make the final stack call. From a competitive standpoint the key point is that **the core engine and the CLI must be shared**, because that is the gap no competitor fills.

## Sources
- https://flathub.org/apps/ch.x29a.playitslowly
- https://wiki.linuxaudio.org/apps/all/play_it_slowly
- https://github.com/jwagner/playitslowly
- https://github.com/aFunkyBass/slowplay
- https://alternativeto.net/software/amazing-slow-downer/
