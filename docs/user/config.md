<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Configuration

Lento works without a config file. The window's Settings (`Ctrl+,`) writes the file for you and
keeps your comments; you can also edit it by hand. A mistake never stops Lento: a bad or
unknown key is reported as a warning and the built-in value is used.

## Where things live
| What | Where (Linux) |
|---|---|
| Config file | `$XDG_CONFIG_HOME/lento/config.toml` (usually `~/.config/lento/config.toml`) |
| Sessions (per-song settings, loops, markers) | `$XDG_DATA_HOME/lento/sessions/` |
| Stem models | `$XDG_DATA_HOME/lento/models/` |
| Stem cache | `$XDG_CACHE_HOME/lento/stems/` |

Use another file with `--config PATH` or `LENTO_CONFIG`. A file you name that does not exist
is an error; a missing default file is fine.

## Environment variables
| Variable | Effect |
|---|---|
| `LENTO_CONFIG` | config file to use |
| `LENTO_DEVICE` | output device |
| `LENTO_SESSION_DIR` | where sessions are stored |
| `LENTO_LOG` | log filter, for example `LENTO_LOG=debug` |

Order of precedence, strongest first: command-line flag, environment, the song's session,
config file, built-in default.

## Keys
```toml
[defaults]            # for songs without a session
speed = "100%"
pitch = "0"
quality = "best"      # best | fast

[audio]
device = ""           # empty: the system default; a new device applies after a restart

[playback]
rewind_on_stop = 0    # seconds, 0 to 60

[practice]
crossfade_ms = 10     # loop crossfade, 5 to 20
nudge_ms = 10         # nudge step, 1 to 1000
pre_roll = 0          # seconds before A, 0 to 10
count_in = 0          # beats, 0 to 8

[render]
bits = "24"           # 16 | 24 | 32f
dither = "tpdf"       # tpdf | none

[gui]
theme = "system"      # system | dark | light | high-contrast
ui_scale = 1.0        # 0.75 to 2.0
language = "auto"     # auto | en | sv
playhead_offset_ms = 0  # -500 to 500; positive: the sound arrives late
sidebar = "open"      # open | closed
drawer = "open"       # open | closed
drawer_tab = "loops"  # loops | eq | trainer | export
trainer_strip = "shown"  # shown | hidden
first_run_hint = true # false: the three-step first-run hint stays dismissed
sidebar_width = 220   # library sidebar width (px, 160-480); saved when you drag its edge
drawer_width = 340    # side drawer width (px, 340-600); saved when you drag its edge

[eq.presets.1]        # your own EQ preset; keys "1" to "10" are the numbered slots
name = "Warm"
preamp_db = 0
bands = [3, 2, 1, 0, 0, 0, 0, 0, 0, 0]   # exactly ten numbers, in dB
```
Values here are examples, not necessarily the defaults. Numeric values outside their range are
clamped with a warning.

`gui.language` chooses the window's language: `auto` follows the system, `en` is English and
`sv` is Swedish. (Added with the translation work; older builds report it as an unknown key.)

## The window's Settings
- **Appearance:** Theme (System, Dark, Light, High contrast) and UI scale.
- **Playback:** Quality, Loop crossfade, Nudge step, Pre-roll, Count-in, Rewind on stop.
- **Output:** Device, and a playhead offset of -5 or +5 ms to match your audio hardware.

## Logs
Lento prints nothing to the log unless asked. Set `LENTO_LOG` (for example `warn`, `info`,
`debug`) to see messages on the terminal where you started it; `-v` and `-q` on the command
line change how much `lento` says.
