# T4-A2: CLI design (placeholder binary: `slowdown`)

## 0. Principles (borrowed from the conventions)
- **One engine, thin CLI.** The CLI is a client of the same `engine` crate as the GUI: no DSP lives in the CLI. Every CLI flag maps 1:1 onto a field in the shared `Session`/`RenderJob` struct, so the GUI and CLI cannot drift apart.
- **git-style subcommands** (`slowdown <cmd>`), with `clap` derive (Rust). Long flags everywhere, short flags only for the most common ones.
- **From sox:** `-` means stdin or stdout, plus `-t/--type` to name the format when piping. **From ffmpeg:** `-ss/-to` style range flags and `-y/-n` for overwriting. **From rubberband:** separate time and pitch flags, plus an engine-quality switch. **From mpv:** live key controls, `--ab-loop-a/b`, and `--input-ipc-server` for JSON IPC.
- Human-readable output goes to stderr and data goes to stdout, so stdout stays safe to pipe.

## 1. Command structure
| Command | Purpose |
|---|---|
| `play FILE` | Interactive TUI player (ratatui + crossterm): live speed, pitch, loop and markers. |
| `render FILE -o OUT` (alias `export`) | Offline processing with speed/pitch/EQ/range/karaoke, writing a file or stdout. |
| `batch GLOB... --out-dir DIR` | Runs `render` over many files in parallel (`-j N`). |
| `info FILE...` | Metadata, duration, sample rate, channels, detected tempo/key (optional), session status. |
| `session show/edit/set/markers/reset/path FILE` | Inspect or change the saved per-song settings. |
| `devices` | Lists audio output devices (PipeWire/ALSA/JACK). |
| `ctl CMD` | Sends a command to a running player over IPC (see section 5). |
| `completions SHELL`, `man` | Generate shell completions and man pages (clap_complete / clap_mangen). |

## 2. Value syntax (shared parser, also used by the GUI's text fields)
- **Speed:** `75%`, `0.75` or `0.75x` all mean the same thing. A plain number of 5 or more is read as a percentage (`75` means 75%). The allowed range is 10%–400% (it can be capped by the engine). `--bpm-target 96` together with a detected or `--bpm 120` gives speed = 96/120.
- **Pitch:** `-2` (semitones), `+3st`, `-2st+15c`, `+0.5` (fractional semitones), `-35c`. Optional `--tune 440>442` is a fine-tune expressed as a reference-frequency ratio.
- **Time:** `83.5` (seconds), `1:23.500`, `1:02:03.250`, `@marker` (marker name from the session), `@marker+2.0` (offset), `@3` (marker index), `start`, `end`. Bars (`12b`) are deferred to v2 and only work when a beat grid exists.
- **Range:** `--range 1:00-1:30`, `--range @verse..@chorus`, or `--from/--to` (aliases `-ss/-to` for people who know ffmpeg).

## 3. Flag spec

**Global:** `-v/-q` (verbosity), `--json`, `--config PATH`, `--no-session` (ignore saved settings), `--session PATH`, `--no-color`, `--engine {rubberband-r3,rubberband-r2,signalsmith,…}`, `--quality {draft,normal,best}`.

**Shared DSP flags (play/render/batch):**
```
-s, --speed SPEED          -p, --pitch PITCH         --formant (preserve formants)
--range A-B | --from T --to T
--loop A-B                 --loop-count N (render: repeat the section N times)
--eq "60:+3,1k:-2,8k:+1"   (freq:gain[:q] list; or --eq-preset NAME)
--karaoke {off,center-cut,lowpass-center} --karaoke-amount 0..1
--channel {stereo,left,right,mono,swap}   --gain DB   --normalize[=-1dB]
--fade-in T --fade-out T   --count-in N (adds N clicks before the loop, at the slowed tempo)
```

**render/batch only:** `-o OUT` (`-` for stdout), `-t/--type {wav,flac,mp3,ogg,opus}` (otherwise inferred from the extension), `--bits {16,24,32f}`, `--rate HZ`, `--bitrate 192k`, `--dither {tpdf,none}`, `-y/--overwrite` and `-n/--no-overwrite`, `--name-template "{stem}-{speed}pct{pitch:+}st.{ext}"`, `--split-markers` (one file per marker region), `--tags copy|none`.

**play only:** `--device NAME`, `--start T`, `--paused`, `--no-tui` (plain stderr status line), `--input-ipc-server PATH`, `--ab-loop-a/--ab-loop-b` (mpv aliases).

**info:** `--tempo` (runs beat detection, slower), `--key`, `--waveform N` (emits N peak pairs, useful for scripts and thumbnails).

**Examples**
```sh
slowdown play solo.flac -s 70% -p -2 --loop @solo..@solo-end
slowdown render song.mp3 -s 0.8 -p +1st-20c --range 1:12.5-1:48 -o lick.flac
slowdown render song.mp3 --bpm-target 90 --eq "100:-6" --karaoke center-cut -o - -t wav | aplay
curl -s https://…/track.ogg | slowdown render - -t ogg -s 85% -o - | sox -t wav - out.mp3
slowdown batch 'lessons/*.mp3' -s 75% --out-dir slow/ -j 4 --json
slowdown render tune.wav --split-markers --name-template "{stem}-{marker}.wav"
slowdown info *.flac --tempo --json | jq '.[] | {file, bpm}'
slowdown session set song.mp3 speed=70% pitch=-2
slowdown session markers song.mp3 add verse 0:32.1
slowdown session edit song.mp3           # opens $EDITOR on the TOML/JSON
```

### `play` TUI layout and keys
Top row: title and artist. Middle: a mini waveform (braille or block characters, about 2 rows) with the playhead, A/B brackets and marker ticks. Bottom: progress bar, time / duration, speed, pitch, loop status and engine CPU %. A `?` overlay lists the keys.

| Key | Action | Key | Action |
|---|---|---|---|
| Space | play/pause | `[` `]` | speed −/+5% (Shift: ±1%) |
| ← → | seek ±5 s (Shift ±1 s) | `-` `=` | pitch −/+1 st (Shift: ±10 c) |
| `a` `b` | set loop A / B at the playhead | `l` | toggle loop, `L` clear |
| `m` | add marker (asks for a name) | `1`–`9` | jump to marker N |
| `,` `.` | nudge the loop edge selected with Tab by ±10 ms | `0` | reset speed and pitch |
| `k` | cycle karaoke modes | `e` | toggle EQ bypass |
| `s` | save session now | `r` | render the current loop to a file (prompts for the name) |
| `q` | quit (auto-saves the session unless `--no-session` is set) | `?` | help |

Keymap overrides go in `[keys]` in the config file.

## 4. Machine-readable output, exit codes, piping
- **`--json`**: `info` and `session show` print one JSON document. `render`/`batch` print NDJSON events on stdout: `{"event":"progress","file":…,"pct":42.1}`, `{"event":"done","file":…,"output":…,"duration_s":…}`, `{"event":"error","file":…,"code":"decode_failed","message":…}`. When `-o -` sends audio to stdout, JSON goes to stderr or to `--json-fd N`. The schema is versioned (`"schema":1`) and documented as a stable interface.
- **Exit codes** (sysexits-flavoured, kept small):
  - `0` ok
  - `1` generic failure
  - `2` usage error (clap default)
  - `3` input not found or unreadable
  - `4` decode or unsupported format
  - `5` output exists (with `-n`) or is unwritable
  - `6` audio device error
  - `7` IPC: no running player
  - `8` batch: partial failure (some files failed)
  - `130` interrupted (SIGINT)
- **stdin:** `-` as input. Decoding uses symphonia (format probing works on non-seekable streams for most containers; give `-t` when probing fails). The input is buffered fully into memory, because a range or loop needs seeking. `play -` is allowed but warns about memory use.
- **stdout:** `-o -` writes streaming WAV (the RIFF size is set to 0xFFFFFFFF, which sox and ffmpeg accept) or `-t raw --rate --bits` for raw PCM. Refuse to write binary audio to a TTY unless `--force`.
- Progress bars only appear when stderr is a TTY. `--progress=never|auto|always`.

## 5. Interop: sessions, config, env
- **Session files are the shared contract with the GUI.** Proposed format: one TOML (or JSON; Team 1/3 decide) file per song, holding speed, pitch, EQ, karaoke, loops[], markers[] (name, time, colour), last position, and an engine version tag. **Key:** a content hash (xxh3 of the first and last N MB plus the duration) with the path as a hint, so files survive being renamed. **Location:** `$XDG_DATA_HOME/slowdown/sessions/<hash>.toml`, with an optional sidecar `song.mp3.slowdown` next to the file (`--sidecar` or a config option) for people who carry their library between machines.
  - The CLI reads the session by default. Explicit flags override session values for this run only. `--save` writes the effective settings back. `play` auto-saves; `render` never writes the session unless `--save` is given.
  - Concurrency: write atomically (temp file plus rename), and a GUI that is open on the same file watches it with inotify and reloads.
- **Config:** `$XDG_CONFIG_HOME/slowdown/config.toml`, shared with the GUI. Sections `[defaults]` (speed step, engine, quality, output format), `[keys]`, `[render]` (name template, bit depth), `[audio]` (device, latency), `[eq.presets.*]`. `slowdown config path|show|edit` can be a small subcommand or folded into `session`.
- **Precedence:** CLI flag > env > session file > config > built-in default.
- **Environment variables:**
  - `SLOWDOWN_CONFIG`, `SLOWDOWN_SESSION_DIR`, `SLOWDOWN_ENGINE`, `SLOWDOWN_DEVICE`
  - `SLOWDOWN_IPC` (default socket path for `ctl`)
  - `NO_COLOR` is honoured
  - `SLOWDOWN_LOG` (tracing filter, like `RUST_LOG`)

## 6. Headless/IPC control mode: worth it? **Yes, scoped small.**
**Why:** foot pedals are a core use case for musicians, because both hands are on the instrument. Most pedals present as a keyboard (which the TUI or GUI already handles) or as MIDI (that is a feature of its own). IPC covers everything else: custom pedals, Stream Deck, window-manager hotkeys (`bindsym … exec slowdown ctl speed -5%`), and scripted practice routines ("loop 4 times at 60%, then 70%, …"). mpv shows that JSON IPC is cheap to build and gets heavy use.

**Design:**
- `play --input-ipc-server $XDG_RUNTIME_DIR/slowdown.sock` (on by default in the GUI too, so `ctl` drives either front end). Also `slowdown play --headless FILE` (no TUI, no window) for a Raspberry Pi practice box.
- Protocol: **newline-delimited JSON-RPC 2.0** over a Unix socket, mode 0600, never TCP by default. Methods: `play`, `pause`, `toggle`, `seek {t, relative}`, `set {speed|pitch|eq|karaoke}`, `loop.set {a,b}`, `loop.toggle`, `marker.add/goto`, `load {path}`, `get {prop}`, `subscribe {props}`. Notifications such as `{"method":"position","params":{"t":12.3}}` (throttled), `loop.wrapped` and `ended`.
- `slowdown ctl` is the client: `slowdown ctl speed -5%`, `slowdown ctl loop toggle`, `slowdown ctl get position --json`, `slowdown ctl raw '{"jsonrpc":"2.0",…}'`.
- Defer: MPRIS (D-Bus) gives desktop media keys and KDE Connect almost for free. Put it in v1.1 as a thin adapter over the same command enum. MIDI input (`--midi-map pedal.toml`) is v2. OSC can come later if users ask for it.
- **Implementation note:** the engine exposes a single `Command` enum and a `State` snapshot. TUI keys, GUI widgets, JSON-RPC, MPRIS and MIDI are all just producers of `Command`. This keeps the IPC cost close to the cost of a serde derive.

**Not worth it:** a long-running system daemon or a multi-client server with authentication. A per-player socket is enough.

## 7. Name ideas (original, a trademark/clash search is still needed)
1. **Woodshed** / `woodshed` (jazz slang for practising hard; the CLI could be `shed`).
2. **Lentando** / `lentando` (musical term, "slowing down").
3. **Ritardo** / `ritardo`.
4. **Tardigrade** / `tardi` (slow creature; memorable).
5. **Earmill** / `earmill` (a mill for ear training and transcription).

Avoid "Slow Downer", "Amazing" and "Transcribe!" (another commercial product).

## 8. Open questions for other teams
- Session file format, hash key and sidecar policy need one decision shared with the GUI agent (T4-A1) and the engine team.
- Which time-stretch engines ship by default (rubberband is GPL, which is fine) determines the values allowed by `--engine`.
- Is tempo detection (`info --tempo`, `--bpm-target`) in scope for v1?
