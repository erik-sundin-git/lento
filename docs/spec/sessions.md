# Sessions: per-song memory

The program remembers each song's practice state and restores it when the song is opened again, from the GUI or the CLI. The on-disk format (JSON layout, hash key, sharding, migrations) is defined in `docs/research/t3-a2-architecture.md` §3 and is not redefined here. Where that note uses the old working name in paths or field values, implementations use `lento` instead.

**Frozen for 1.0.** Session format version 1 is frozen by `crates/session/tests/fixtures/session-v1-full.json` (checked by `crates/session/tests/v1_freeze/mod.rs`). Later changes are additive or go through a migration; removing or renaming a field is a breaking change.

## Storage and identity

### SPEC-SESS-001 [MVP] One session per song, keyed by content
- AC1: each song has at most one session, stored in the central store under `$XDG_DATA_HOME/lento/sessions/`.
- AC2: the session is found by the file's content key (fast hash of the first and last MiB plus size), so renaming or moving the file keeps its session.
- AC3: two byte-identical copies of a song share one session.
- AC4: a changed file (re-encoded or retagged) is looked up by its last known path as a fallback; the GUI then asks whether to reuse the old session ("relink"), and the CLI warns and reuses it only with `--relink`.
- AC5: `LENTO_SESSION_DIR` overrides the store location.

### SPEC-SESS-002 [v1] Sidecar mode
- AC1: optionally (config setting or `--sidecar`), the session is written next to the song as `<file name>.lento.json`, for portable libraries.
- AC2: lookup order: sidecar, then the central store by content key, then the path index.
- AC3: if the song's folder is not writable, the program falls back to the central store and warns once.

### SPEC-SESS-003 [MVP] Safe writes
- AC1: writes are atomic (temporary file, flush, rename). Killing the process during a write leaves either the old or the new session, never a broken one.
- AC2: a session that cannot be parsed is renamed with a `.corrupt-<timestamp>` suffix, the song opens with defaults, and a warning is shown.
- AC3: fields the program does not know (written by a newer version) are kept unchanged when it saves.
- AC4: a session with a newer major format version is opened read-only, with a warning.

## What is stored

### SPEC-SESS-010 [MVP] Stored fields
A session stores the following (MVP unless marked):
- Song identity: content key, last known path, title, duration, sample rate.
- Speed, pitch (semitones and cents), quality mode, bypass state, volume.
- Playhead position and the last start point.
- The temporary loop (A, B, looping on/off) and which named loop is active.
- Named loops: id, name, slot, A, B, stored speed; [v1] pitch and EQ when "loop owns settings" is on.
- Markers: id, time, label, colour.
- Pre-roll, gap and count-in settings, including the "every pass" switches.
- The tempo grid (BPM, downbeat, beats per bar) and the snap setting (`SPEC-LOOP-030/031`); `tempo.source` is `"auto"` when the grid came from the song analysis, absent when the user set it (M7-07, additive).
- Trainer settings; [v1] per-loop trainer progress and personal best.
- [v1] Balance, channel mode, EQ (bypass, preamp, band gains).
- [v1] Free-text song notes.
- The time of the last update.

Criteria:
- AC1: all times are stored as seconds of the original song (`README.md`), never as sample counts or output time.
- AC2: round trip: save, quit, reopen restores every field above exactly (times to 1 µs).
- AC3: the same session opened at a different device sample rate restores the same loop points in source time.

### SPEC-SESS-011 [MVP] Not stored per song
Device, buffer size, theme, key bindings, MIDI mappings, EQ presets and export defaults are program-wide config (`$XDG_CONFIG_HOME/lento/config.toml`), not session data.

## Behaviour

### SPEC-SESS-020 [MVP] Restore on open
- AC1: opening a song with a session restores its stored state before playback starts; the playhead goes to the stored position.
- AC2: opening a song without a session uses defaults: 100%, 0 st 0 c, no loop, playhead at 0.
- AC3: `--no-session` (CLI) or holding Shift while opening (GUI) ignores the session for that run and does not write one.
- AC4: restored values outside current limits (for example a loop beyond a shortened file) are clamped, with a warning.

### SPEC-SESS-021 [MVP] Automatic save
- AC1: the GUI and `lento play` save the session automatically at most 2 s after the last change, on song change, and on normal exit.
- AC2: `lento render` and `info` never write the session unless `--save` is given.
- AC3: a song that was only opened and played (no setting changed) gets a session storing just the position, so it appears in recent files.
- AC4: explicit save (Ctrl+S in the GUI, `s` in the TUI) writes at once.

### SPEC-SESS-022 [MVP] CLI and GUI share sessions
- AC1: a loop saved in the GUI is used by `lento render FILE --loop @<name>` without further steps, and vice versa.
- AC2: [v1] a GUI that has the song open notices an external change to its session (file watch) and reloads it, unless it has unsaved changes, in which case it asks.

### SPEC-SESS-023 [MVP] Recent files
- AC1: the program keeps a list of the 20 most recently opened songs (path, title, time opened), shared by GUI and CLI.
- AC2: entries whose file is missing are shown greyed out and can be removed; opening one offers to locate the file.
- AC3: the list can be cleared.

### SPEC-SESS-024 [v1] Reset song
One action resets speed, pitch, volume, balance, channel mode and EQ to defaults, keeping loops and markers. A second, confirmed action deletes the whole session.

### SPEC-SESS-025 [v1] Playlists
- AC1: a playlist is an ordered list of songs; each song keeps its own session.
- AC2: add, remove, reorder and save playlists; import and export `.m3u` / `.m3u8`.
- AC3: auto-advance to the next track can be switched on or off; [v1] "loop playlist".

### SPEC-SESS-026 [v2] Sync
The central store can be placed in a user-chosen sync folder; concurrent edits on two machines keep the newer file and store the other as a conflict copy.

Sources: `docs/research/t3-a2-architecture.md` (§3, §4), `docs/research/t4-a2-cli.md` (§5), `docs/research/t1-a3-stories-scope.md` (S7, S10, S15, S24), `docs/research/t1-a1-feature-inventory.md` (§3, §5), `PLAN.md` (§2 Sessions, M2); XDG Base Directory Specification (https://specifications.freedesktop.org/basedir-spec/latest/).
