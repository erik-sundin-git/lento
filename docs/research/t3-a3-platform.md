# T3-A3: Platform Integration and Controllers

Scope: Linux desktop integration, hands-free control, the line between portable and platform-specific code, accessibility and i18n. This draft assumes a Rust stack (other teams pick the GUI toolkit). Library picks are given for Rust, with notes where the toolkit choice changes the answer.

## 0. Core principle: one Action bus

Every input source (GUI widgets, keyboard, MIDI, HID pedal, gamepad, MPRIS, global shortcut, CLI/IPC) turns into a single `Action` enum (`PlayPause`, `Stop`, `SetLoopA`, `SetLoopB`, `ToggleLoop`, `JumpToLoopStart`, `NextLoop/PrevLoop`, `SpeedStep(±)`, `SetSpeed(f32)`, `PitchStep(±)`, `Nudge(±ms)`, `Preset(n)`, ...) and goes to the engine controller. Controllers are adapters that emit `Action`s, so none of them touch the engine directly. That makes each adapter small, testable without hardware (feed synthetic events), and optional behind a Cargo feature.

## 1. Linux desktop

**MPRIS (media keys, GNOME/KDE widgets, KDE Connect, headset buttons).** Use the `souvlaki` crate. It wraps MPRIS on Linux, MPNowPlayingInfoCenter/MPRemoteCommandCenter on macOS and SMTC on Windows behind one API, so the port is free. If we need more of MPRIS than souvlaki exposes, use `mpris-server` (zbus-based, pure Rust, no libdbus). MPRIS has a `Rate` property with `MinimumRate`/`MaximumRate`. Map it to tempo (for example 0.25–1.5) so desktop widgets that show rate reflect the slow-down. Expose `Position`/`Seek`, metadata from tags, and `CanGoNext/Previous` mapped to next/previous loop. Media keys work globally even on Wayland through MPRIS. This is the cheapest "global hotkey" we have.

**XDG directories.** Use `directories` (`ProjectDirs::from("org", "<proj>", "<app>")`). It resolves the XDG paths, `~/Library/...` on macOS and `%APPDATA%` on Windows.
- `$XDG_CONFIG_HOME/<app>/`: settings, key/MIDI/HID mappings (TOML/JSON, human-editable, shareable "templates" like ASD's).
- `$XDG_DATA_HOME/<app>/`: per-song state (loops, markers, speed/pitch/EQ) keyed by content hash plus path, user presets.
- `$XDG_STATE_HOME/<app>/`: recent files, window geometry, logs. `directories` has `state_dir()` on Linux only, so fall back to the data dir elsewhere.
- `$XDG_CACHE_HOME/<app>/`: waveform peak files and decoded/analysis caches (safe to delete).

**.desktop, MIME, AppStream.** Ship `<app-id>.desktop` with `MimeType=audio/mpeg;audio/flac;audio/x-wav;audio/ogg;audio/mp4;audio/aac;audio/x-aiff;audio/opus;video/mp4;`, `Exec=<bin> %F`, and `Categories=AudioVideo;Audio;Music;Education;`. Use the reverse-DNS app-id everywhere: file name, Wayland `app_id`, D-Bus name (`org.mpris.MediaPlayer2.<app>`) and Flatpak id. Wayland compositors match the window to the .desktop file and icon through `app_id`, and a mismatch gives a generic icon. Ship an AppStream `metainfo.xml` for software centers and Flathub. Don't claim to be the default handler. List the types and let users pick.

**Drag-and-drop.** Accept `text/uri-list` and decode `file://` URIs, including percent-encoding and non-UTF-8 paths (keep `PathBuf`, never `String`). Under Flatpak, dropped files arrive as document-portal paths (`/run/user/$UID/doc/...`). Treat them as opaque paths and don't hash on the path alone. DnD over Wayland works through the toolkit (winit, GTK and Qt all support it). Also handle multiple files as a playlist.

**Wayland vs. X11 quirks.**
- No global key grabs on Wayland (see §2). No app-controlled window positioning, so don't persist x/y on Wayland, only size.
- Fractional scaling: the waveform view must render at the real buffer scale. Test at 125%/150%.
- Clipboard and DnD need focus/serials. Don't attempt background clipboard writes.
- "Always on top" (handy for practice over a sheet-music app) isn't available on GNOME Wayland. Make it best-effort.
- Test under GNOME, KDE and a wlroots compositor (Sway/Hyprland), plus XWayland and a pure X11 session.

**PipeWire specifics.**
- *API path.* Go through `cpal`. Its ALSA backend runs on PipeWire via pipewire-alsa on every mainstream distro, and the same code gives CoreAudio/WASAPI later. Native PipeWire/PulseAudio hosts in cpal are recent or in progress. Keep the backend selectable behind our own `AudioOutput` trait, so a direct `pipewire-rs` backend can be added if ALSA-compat turns out limiting (stream naming, media role, node properties). JACK through cpal's `jack` feature is optional for pro users.
- *Latency.* This is a playback tool, not live monitoring, so prefer stability: about 20–40 ms buffers (1024 frames at 48 kHz is fine). What users perceive as latency is control response (slider to audible change) and playhead/visual sync. Compensate the drawn playhead by the reported output latency (cpal `StreamInstant`/timestamp). Bluetooth sinks add 100–250 ms, so offer a manual A/V offset. Natively, set `node.latency` (for example `1024/48000`); under ALSA-compat the buffer size request maps to it. `PIPEWIRE_LATENCY` is a useful debug knob, worth documenting.
- *Sample rate.* The PipeWire graph usually runs at 48 kHz and only switches if `default.clock.allowed-rates` permits. Don't rely on rate switching. Open the device at its preferred/default rate and resample once at the end of our DSP chain (the time-stretch stage can absorb it: output rate is a stretch parameter). Never ask for the file's rate and assume we got it.
- *Device switching and hot-plug.* By default, open the "default" device and let WirePlumber move our stream when the user changes output in the desktop settings or plugs in headphones. That needs no code. If the user pins a specific device and it vanishes, cpal reports a stream error: pause, fall back to default, and notify. Enumerate devices on demand when the settings dialog opens, plus periodic polling, rather than relying on hot-plug callbacks (cpal has none portable). A native PipeWire backend could watch the registry later.
- *Stream metadata.* Set app name/icon (`application.name`, `media.role=Music`) so pavucontrol and desktop volume mixers show it properly. This works via `PULSE_PROP`/ALSA-compat env or the native backend.

## 2. Hands-free control

**What ASD does (from ronimusic.com, "remote controlling Amazing Slow Downer").** It has two input classes: (a) **MIDI** from any device, with a "MIDI Commands" dialog, an input-port selector, per-action **learn**, and importable **template files**; (b) **USB HID button commands** (v3.3.5+) from foot pedals, IR remotes, and so on. The examples it names are the VEC Infinity IN-USB-2 pedal (a raw HID device, *not* a keyboard), Frontier Tranzport, iRig BlueBoard, Korg nanoKONTROL 2/Studio (BT MIDI). The public page doesn't list the exact actions. Our action list in §0 is our own design, covering the obvious transport, loop, speed and pitch set. We should match the *capabilities* (learn plus shareable templates for both MIDI and HID).

**MIDI: `midir`.** Backends are ALSA sequencer on Linux (PipeWire bridges ALSA seq, so USB and BLE MIDI devices show up), CoreMIDI on macOS and WinMM/WinRT on Windows. Support:
- Learn mode: press a button, and we capture (status, channel, note/CC/PC, value semantics).
- Bindings: Note On, CC (momentary button versus absolute value, for example CC → `SetSpeed` across 25–150% for an expression pedal, with smoothing), Program Change → `Preset(n)`, optionally MMC/MIDI clock-free transport.
- Virtual input port (`midir` supports it on ALSA/CoreMIDI) so other software can drive us.
- Hot-plug: re-scan ports periodically and reconnect a remembered port by name. ALSA seq client IDs change.
- Bluetooth MIDI on Linux: pairing is handled by BlueZ (needs the `midi` plugin enabled, which varies by distro). Document it rather than code it.

**Page-turner pedals (PageFlip, AirTurn, Donner, cheap BT/USB).** Almost all present as **HID keyboards** sending PageUp/PageDown, arrows, Space or Enter. Fully rebindable in-app key bindings with a "press key to bind" UI and pedal presets (AirTurn modes) cover them. Caveat: they only work while our window has focus. Musicians often have sheet music in front, so offer the global options below.

**Raw HID pedals (Infinity IN-USB-2 and similar).** Use `hidapi` (Linux hidraw, IOKit, Windows HID) with HID-report learn (capture the report diff → button N). On Linux this needs a **udev rule** (`TAG+="uaccess"` for the VID/PID) shipped in packaging. Flatpak can't access hidraw without `--device=all`, so make it an optional feature. Reading `/dev/input/event*` via `evdev` to catch keyboard-type pedals globally needs the `input` group. Offer it as an opt-in for power users only and document the security implication (it's effectively a keylogger capability).

**Global hotkeys.**
- X11, macOS, Windows: `global-hotkey` crate.
- Wayland: no grabs. Use the **`org.freedesktop.portal.GlobalShortcuts`** portal via `ashpd`. It's supported by KDE Plasma, GNOME (47/48+), Hyprland and others, with gaps on some wlroots setups. The user approves and rebinds in a system dialog, so we only declare action IDs plus suggested triggers.
- Universal fallback: an **IPC/CLI control channel** (`<app> ctl play-pause`, `ctl speed -5`, `ctl loop toggle`) over D-Bus on Linux (we already have zbus for MPRIS; add a custom interface) and a local socket/named pipe elsewhere (`interprocess` crate). Users can bind any compositor shortcut to it, and it doubles as the CLI ↔ GUI bridge and the single-instance mechanism ("open file in running instance").

**Gamepads: `gilrs`** (evdev, XInput/WGI, IOKit). Low priority, but cheap through the Action bus. Useful for wireless footswitch hacks and accessibility. Map buttons through the same learn UI.

## 3. Portable vs. platform-specific

| Concern | Abstraction (portable) | Platform-specific bits |
|---|---|---|
| Audio out | `cpal` behind own `AudioOutput` trait | optional native PipeWire backend; device-naming quirks |
| Decoding | `symphonia` (other team) | none |
| Media keys / now-playing | `souvlaki` | MPRIS `Rate` extras (Linux) |
| Dirs | `directories` | `XDG_STATE_HOME` fallback |
| File dialogs | `rfd` with `xdg-portal` feature (no GTK dep, works in Flatpak) | none |
| MIDI | `midir` | BLE pairing docs per OS |
| HID | `hidapi` | udev rules (Linux), entitlements (macOS sandbox) |
| Global hotkeys | `global-hotkey` + `ashpd` portal | Wayland path is separate code |
| IPC / single instance | trait; zbus (Linux), `interprocess` (others) | D-Bus service file |
| Gamepad | `gilrs` | none |
| Desktop integration | none | .desktop/metainfo/MIME (Linux), Info.plist UTIs (macOS), registry/MSIX file associations (Windows) |

Put everything platform-touching in one `platform` crate with `cfg(target_os)` modules and Cargo features (`mpris`, `midi`, `hid`, `gamepad`, `global-hotkeys`). The core engine and CLI build with none of them. CI should build Windows and macOS targets from day one (even with no packaging) so portability rot is caught early. macOS-specific gotchas for later: microphone permission isn't needed (output only), Apple Silicon codesigning, and the HID/MIDI entitlements under App Sandbox.

## 4. Accessibility and i18n

**Accessibility.** The answer depends on the GUI toolkit, and that should be a selection criterion for Team 3. GTK4 and Qt speak AT-SPI natively. For Rust-native UIs, **AccessKit** provides AT-SPI/UIA/NSAccessibility. egui integrates it, Slint has its own AT-SPI support, and iced support is partial/in progress. Requirements regardless of toolkit:
- Every control is keyboard-reachable, with a visible focus ring and no hover-only functions.
- Custom widgets (waveform, A/B loop handles, speed/pitch knobs) expose role (slider), name, value text ("Speed 75 percent", "Loop start 1:23.4") and step increments.
- Announce state changes (loop set, speed changed) through live regions/notifications. Verify with Orca on GNOME.
- Respect system dark/high-contrast theme and reduced motion (no mandatory animated waveform scrolling). Minimum target sizes suit touch and pedals.
- The CLI is itself an accessibility path. Keep its output plain, screen-reader-friendly text, with no spinners when not a TTY.

**i18n.** Use **Fluent** (`fluent-rs`/`fluent-bundle`) for UI strings, with locale from `sys-locale`. Externalize strings from the first commit and use English as the source. Format numbers per locale (decimal comma in "75,5 %"), but keep CLI flags and config files locale-independent (dot decimal, ISO). Handle file names as `OsString`/`PathBuf` throughout, and show non-UTF-8 names lossily in the UI only. Read tag metadata (ID3 v1 legacy encodings) with care. Toolkits that support RTL layout should be allowed to mirror, except transport/waveform direction, which stays left-to-right (time axis). Translation can go through Weblate (free for FOSS) once strings stabilize.

## Recommendations (summary)
1. Use a single `Action` bus. All controllers are thin adapters behind Cargo features.
2. MVP: MPRIS via `souvlaki`, rebindable keys (covers page turners), `midir` with learn plus JSON templates, and D-Bus `ctl` CLI. Later: GlobalShortcuts portal, `hidapi` raw pedals, `gilrs`.
3. `cpal` on the default device and let PipeWire route. Resample internally, use 20–40 ms buffers, and compensate the playhead for latency.
4. Pick the GUI toolkit partly on AT-SPI/AccessKit maturity. Use Fluent for i18n from day one.
