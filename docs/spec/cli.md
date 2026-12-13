# Command line: `lento`

The CLI is a thin client of the shared engine: every flag maps to a setting defined elsewhere in this spec, so CLI and GUI results are identical. Value syntax (time, speed, pitch) is in [README.md](README.md) and [playback.md](playback.md).

**Frozen for 1.0.** Subcommands, flags, aliases and positionals are frozen by `apps/cli/tests/cli/snapshots/cli-flags-v1.txt` (checked by `apps/cli/tests/cli/freeze.rs`). After 1.0 only additions are allowed; removing or renaming an entry is a breaking change.

## General

### SPEC-CLI-001 [MVP] Structure and help
- AC1: git-style subcommands: `lento <command> [flags] [args]`. `lento --help`, `lento <command> --help` and `lento --version` work.
- AC2: human-readable messages and progress go to **stderr**; data (JSON, audio on `-o -`) goes to **stdout**.
- AC3: progress bars appear only when stderr is a terminal; `--progress never|auto|always` overrides.
- AC4: `NO_COLOR` and `--no-color` turn off colour.

### SPEC-CLI-002 [MVP] Global flags
`-v` / `-q` (more or less output, repeatable), `--json` (machine-readable output), `--config PATH`, `--no-session` (ignore and don't write the session), `--session PATH` (use this session file), `--quality best|fast` (`SPEC-PLAY-040`). [v1] `--engine NAME` selects the stretch engine (default `rubberband`; `signalsmith` when built).

### SPEC-CLI-003 [MVP] Exit codes
| Code | Meaning |
|---|---|
| 0 | success |
| 1 | other failure |
| 2 | usage error (bad flag or value) |
| 3 | input file not found or unreadable |
| 4 | decode error or unsupported format |
| 5 | output exists (without `-y`) or cannot be written |
| 6 | audio device error |
| 7 | [v1] IPC: no running player |
| 8 | [v1] batch: some files failed |
| 130 | interrupted (SIGINT) |

- AC1: every listed condition returns its code, checked by integration tests.
- AC2: an out-of-range value is not a usage error: it is clamped with a warning (e.g. `--speed 300%` plays at 200%).

### SPEC-CLI-004 [MVP] Shared processing flags
Accepted by `play`, `render` and [v1] `batch`:
- `-s, --speed SPEED` (e.g. `70%`, `0.7`)
- `-p, --pitch PITCH` (e.g. `-2`, `+3st`, `-2st+15c`, `-35c`)
- `--range A-B` or `--from T --to T` (`--ss` is an alias of `--from`); `A-B` may use `..` between `@names`
- `--loop A-B` or `--loop @name`, `--pre-roll SECONDS|Nb|Nbar`, `--gap SECONDS|Nb|Nbar`, `--count-in BEATS`, `--beats-per-loop N`
- `--bpm BPM`, `--downbeat T`, `--beats-per-bar N` (tempo grid, `SPEC-LOOP-030`); `--snap beat|bar|off`
- `--bypass`
- [v1] `--loop-count N`, `--eq "FREQ:GAIN,…"` (nearest band, e.g. `60:+3,1k:-2`), `--eq-preset NAME`, `--preamp DB`, `--channel stereo|left|right|mono|swap|invert`, `--balance -100..100`, `--gain DB`, `--fade-in T`, `--fade-out T`, `--normalize[=DB]`, `--formant`

AC1: an explicit flag overrides the session value for this run only; `--save` writes the effective settings to the session.

## Subcommands

### SPEC-CLI-010 [MVP] `render` (alias `export`)
`lento render INPUT -o OUTPUT [flags]`
- Flags: `-o, --output PATH` (`-` = stdout), `-t, --type wav|flac` ([v1] `ogg|opus|mp3|raw`), `--bits 16|24|32f`, `--rate HZ`, `--dither tpdf|none`, `-y, --overwrite`, `--tags copy|none`, `--save`, `--offline-stretch` (stretch in studied offline mode; sounds slightly different from playback).
- [v1] `--repeat N` (loop export), `--trainer`, `--split-markers`, `--name-template TEMPLATE`, `--bitrate RATE`, `--speed` with a comma-separated list.
- AC1: `lento render in.mp3 -o out.wav --speed 70% --pitch -2st+15c` writes a 16-bit WAV whose length is `1/0.7` of the input ±1 ms.
- AC2: `INPUT` may be `-` (stdin); the input is read fully into memory. If the format can't be detected, `-t` on the input side (`--input-type`) names it.
- AC3: `-o -` writes streaming WAV (size fields set to 0xFFFFFFFF) to stdout, and refuses to write audio to a terminal (exit 2).
- AC4: with `--json`, stdout carries NDJSON events: `progress` (`file`, `pct`), `done` (`file`, `output`, `duration_s`), `error` (`file`, `code`, `message`); each event has `"schema":1`. When audio goes to stdout, the events go to stderr.
- AC5: `--dry-run` prints the effective settings and output names without rendering.

### SPEC-CLI-011 [MVP] `info`
`lento info FILE...`
- AC1: prints duration, format, codec, sample rate, channels, bit depth (when known), tags and session status (none / stored, with counts of loops and markers).
- AC2: `--json` prints one JSON document (an array for several files) with `"schema":1`.
- AC3: [v1] `--waveform N` adds N min/max peak pairs. [v2] `--tempo`, `--key`.

### SPEC-CLI-012 [MVP] `play` (terminal player)
`lento play FILE [flags]`
- Flags: `--start T`, `--paused`, `--no-tui` (plain status line on stderr; keys still read when stdin is a terminal), `--device NAME`. [v1] `--headless` (no terminal UI, no key input; for control over IPC), `--input-ipc-server PATH`.
- AC1: the screen shows title, a block-character waveform overview with playhead, A/B brackets and marker ticks, the time and duration, speed, pitch, loop state, trainer progress and CPU use, and works in an 80×24 terminal and over SSH.
- AC2: keys follow the GUI map (`gui.md`, `SPEC-GUI-020`) wherever a terminal can deliver them, plus `q` (quit and save), `s` (save session) and `?` (key help). Keys a terminal cannot deliver have an alternative shown in the help.
- AC3: marker names and typed times are entered in a one-line prompt.
- AC4: the session is saved on quit unless `--no-session` is set.
- AC5: [v1] keymap overrides from `[keys]` in the config file.
- AC6: [v1] With cached stems, `f` turns the stem mixer on or off. While it is on: Left/Right select a stem, Up/Down change its gain by 1 dB (-60 dB is off), `m` mutes, `s` solos, `0` resets, `1`-`9` apply a stem preset; the mix is saved in the session (owner, 2026-12-10).

### SPEC-CLI-013 [MVP] `session`
- `lento session show FILE` (`--json`): print the stored session.
- `lento session set FILE key=value…`: e.g. `speed=70% pitch=-2`.
- `lento session path FILE`: print the session file path.
- `lento session reset FILE`: reset settings (`SPEC-SESS-024`); `--all` deletes the session after confirmation (or with `-y`).
- `lento session markers FILE list|add NAME T|remove NAME`, `lento session loops FILE list|add NAME A-B|remove NAME`.
- [v1] `lento session edit FILE` opens `$EDITOR`; `session export FILE > pack.json` and `session import FILE pack.json` share loops and markers.
- AC1: `set` rejects unknown keys (exit 2) and validates values like the flags do.

### SPEC-CLI-020 [v1] `batch`
`lento batch INPUTS... --out-dir DIR [flags]`: inputs are files or quoted globs. `-j N` parallel jobs. Each output is named by `--name-template` (default `{stem}-{speed}.{ext}`). Behaviour per `SPEC-EXP-030`.

### SPEC-CLI-021 [v1] `ctl`
`lento ctl COMMAND [args]` sends one action to a running player (TUI or GUI) over the IPC socket (`SPEC-INPUT-040`). Examples: `ctl toggle`, `ctl speed -5%`, `ctl loop toggle`, `ctl get position --json`, `ctl raw 'JSON'`. Exit 7 when no player runs.

### SPEC-CLI-022 [v1] `devices`, `completions`, `man`, `config`
- `devices`: list output devices (`--json`).
- `completions bash|zsh|fish`: print a completion script.
- `man`: write man pages.
- `config path|show|edit`: the config file.

### SPEC-CLI-023 [v1] `stems` and `render --stems` (owner, 2026-12-09)
`lento stems split FILE [--backend builtin|demucs|audio-separator] [--model NAME] [--force]` splits a song into stems with the shared stem facade and stores them in the stem cache (SPEC-DSP-041). The default backend is the built-in model (htdemucs). Progress goes to stderr at least once a second (as `render`: on a terminal or `--progress always`, not with `-q`/`--json`). Ctrl-C cancels within 1 s, leaves no cache entry and exits 130. On success it prints one stem name per line (`--json`: `{file, backend, stems}`); a failure prints the message and exits 1, a bad backend or an unreadable file exits 2. A cached split is not repeated unless `--force`. `lento stems list FILE` prints the cached stems per backend/model (`model: stem, stem, ...`), or `none`. `lento render FILE --stems "bass=off,drums=-6dB,vocals=solo"` renders the stem mix through the normal export path (SPEC-DSP-041 AC6). Entries are `NAME=LEVEL` with LEVEL `off`/`mute`, `solo`, `0dB` or `+-N dB`; names are case-insensitive; an unknown name exits 2 and lists the song's stems. It needs cached stems (otherwise exit 2 and a hint to run `lento stems split`). The session's saved stem mix is the starting point and the flag overrides it per stem; `--stems-backend/--stems-model` pick which cached split to use. Without `--stems`, `render` is unchanged. `lento stems models` lists the built-in models (id, MB, licence, downloaded). `lento stems download [MODEL]` (default htdemucs) fetches the model, checks its SHA-256 and prints the path; Ctrl-C exits 130 and leaves no partial file; a model already present is not downloaded again; an unknown id exits 2. `stems split` never downloads by itself (owner, 2026-12-10).

## Configuration

### SPEC-CLI-030 [MVP] Config file and environment
- AC1: config at `$XDG_CONFIG_HOME/lento/config.toml`, shared with the GUI, with sections `[defaults]`, `[audio]`, `[render]`, `[keys]` and `[eq.presets.NAME]`.
- AC2: environment variables `LENTO_CONFIG`, `LENTO_SESSION_DIR`, `LENTO_DEVICE`, `LENTO_LOG` (log filter); [v1] `LENTO_ENGINE`, `LENTO_IPC`.
- AC3: precedence per `README.md`. An unknown config key gives a warning, not an error.

### SPEC-CLI-031 [v1] Stability
Flags, exit codes and the JSON schemas are frozen at 1.0 and follow semantic versioning afterwards.

Sources: `docs/research/t4-a2-cli.md` (§1–§6), `docs/research/t1-a3-stories-scope.md` (P5, S8, S19, CLI use cases), `docs/research/t3-a2-architecture.md` (§2, §4), `PLAN.md` (M1, M2, M6, M7); clap (https://docs.rs/clap); JSON-RPC 2.0 (https://www.jsonrpc.org/specification); sysexits(3) conventions.
