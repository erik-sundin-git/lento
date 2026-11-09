# Input control: keyboard, MIDI, pedals, media keys, IPC

Musicians control the player with their hands on the instrument. Every input (GUI widgets, keys, MIDI, foot pedals, media keys, global shortcuts, IPC) produces the same set of named **actions**, so all inputs behave identically.

## Actions

### SPEC-INPUT-001 [MVP] Shared action set
Each action has a stable name used in key, MIDI and IPC mappings:

- **Transport:** `play`, `pause`, `toggle-play`, `stop`, `play-from-last-start`, `play-from-loop-start`, `seek` (absolute or relative seconds), `go-start`, `go-end`.
- **Loop:** `set-a`, `set-b`, `toggle-loop`, `clear-loop`, `select-point` (cycle), `nudge` (ms, signed), `save-loop`, `recall-loop` (slot n), `next-loop`, `prev-loop`, `halve-loop`, `double-loop`.
- **Markers:** `add-marker`, `next-marker`, `prev-marker`, `goto-marker` (n).
- **Speed and pitch:** `speed-step` (points, signed), `set-speed` (value), `speed-reset`, `pitch-step` (semitones), `cents-step`, `pitch-reset`, `pitch-toggle`.
- **Practice:** `toggle-count-in`, `trainer-toggle`, `trainer-clean-pass`, `toggle-bypass`.
- **Effects:** `toggle-eq`, `eq-preset` (n), `toggle-karaoke`, `volume-step` (dB).
- **App:** `open`, `save-session`, `export`, `next-track`, `prev-track`, `toggle-stage`, `show-help`.

Criteria:
- AC1: every action is reachable from the keyboard in the GUI and the TUI (default binding or command entry).
- AC2: an action the current state can't perform (e.g. `set-b` with no song) does nothing and reports a short message; it never errors out of the program.
- AC3: actions with values are clamped like their controls (`playback.md`).

## Keyboard

### SPEC-INPUT-010 [v1] Remappable keys
- AC1: every action can be bound to one or more key combinations in Settings › Keyboard, using "press the key to bind".
- AC2: binding a combination already in use shows the conflict and asks whether to move it.
- AC3: bindings are stored in the config file `[keys]` section and shared by GUI and TUI.
- AC4: "restore defaults" returns to the map in `SPEC-GUI-020`.
- AC5: a binding can be marked *hold*: the action runs on press and its opposite on release (e.g. hold-to-play: play while held, pause on release).

### SPEC-INPUT-011 [MVP] Page-turner pedals
Pedals that act as keyboards (PageUp/PageDown, arrows, Space, Enter) work through the default map with no setup: PageDown = toggle-play, PageUp = play-from-last-start. *(manual: tested with one keyboard-type pedal.)*

## MIDI

### SPEC-INPUT-020 [v1] MIDI input
- AC1: the user picks one or more MIDI input ports (USB, and Bluetooth MIDI once paired by the system); the program also offers its own virtual input port.
- AC2: mappable messages: Note On (button), Control Change as a button (value ≥ 64 = pressed) or as a continuous value, Program Change (→ `recall-loop` n or `eq-preset` n).
- AC3: a continuous CC can drive `set-speed` across a chosen range (default 50–100%) or volume, smoothed so a moving expression pedal makes no zipper noise.
- AC4: *learn*: select an action, press "learn", move or press the control; the first matching message is bound. Escape cancels.
- AC5: mappings are saved as a named template (JSON) that can be exported, imported and shared.
- AC6: a port that disappears is re-opened automatically when it returns, within 2 s.
- AC7: tests feed synthetic MIDI events; no hardware is needed.

## Foot pedals (raw HID)

### SPEC-INPUT-030 [v1] Raw HID pedals
Some pedals are not keyboards and send their own HID reports.
- AC1: *learn*: the program records the report change when a pedal button is pressed and binds it to an action; release is detected as well, so *hold* bindings work.
- AC2: templates as for MIDI.
- AC3: this input is an optional build feature. Linux packaging ships a udev rule for known pedals; where device access is impossible (sandboxed packages), the settings page explains why the feature is unavailable.

## Desktop integration

### SPEC-INPUT-040 [v1] IPC control socket
- AC1: a running player (GUI, or `slowdown play`) listens on a Unix socket, default `$XDG_RUNTIME_DIR/slowdown.sock` (override: `--input-ipc-server`, `SLOWDOWN_IPC`), with permissions 0600. It never listens on the network.
- AC2: protocol: newline-delimited JSON-RPC 2.0. Methods are the action names above plus `get` (property: `position`, `speed`, `pitch`, `loop`, `state`, `file`), `load` (path) and `subscribe` (properties). Notifications: `position` (at most 10 per second), `loop-wrapped`, `ended`, `state`.
- AC3: `slowdown ctl` is the client (`SPEC-CLI-021`).
- AC4: the GUI also uses the socket for single-instance behaviour: a second `slowdown-gui FILE` sends `load` and exits.
- AC5: invalid requests get a JSON-RPC error response; they never crash the player.

### SPEC-INPUT-041 [v1] Media keys and MPRIS
- AC1: the player registers on the session bus as an MPRIS media player, with title and artist metadata, playback status, position and seek.
- AC2: media keys and desktop widgets: play/pause, stop, next = `next-loop` (or `next-track` when no loop exists), previous = `prev-loop` (or `prev-track`).
- AC3: the MPRIS rate reflects the speed (0.2–2.0), and setting it from outside sets the speed.
- AC4: works on Wayland and X11 desktops without the window in front.

### SPEC-INPUT-042 [v1] Global shortcuts
- AC1: actions can be bound to global shortcuts that work while another window has focus: through the desktop's global-shortcuts portal on Wayland, or directly on X11.
- AC2: global shortcuts are off by default and are listed separately from in-window keys.
- AC3: where no portal exists, the settings page suggests binding a desktop shortcut to `slowdown ctl ACTION`.

### SPEC-INPUT-043 [v2] Phone remote and gamepad
A remote page on the local network (opt-in, paired by code) with big transport, loop and speed buttons; and gamepad buttons as another input source.

## Acceptance for the whole area

### SPEC-INPUT-050 [v1] Hands-free practice session
*(manual)* With only a two-button foot pedal (one keyboard-type, one MIDI), a user can: start and stop playback, set A and B while listening, restart the loop, and step the speed up and down. No mouse or computer keyboard is touched.

Sources: `docs/research/t3-a3-platform.md` (§0, MIDI, HID, MPRIS, global shortcuts, IPC), `docs/research/t4-a2-cli.md` (§6), `docs/research/t4-a1-gui-ux.md` (§4), `docs/research/t1-a1-feature-inventory.md` (§7), `docs/research/t1-a3-stories-scope.md` (S6, S18), `PLAN.md` (M5); MPRIS D-Bus interface specification (https://specifications.freedesktop.org/mpris-spec/latest/); XDG Desktop Portal GlobalShortcuts (https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.GlobalShortcuts.html); JSON-RPC 2.0 (https://www.jsonrpc.org/specification).
