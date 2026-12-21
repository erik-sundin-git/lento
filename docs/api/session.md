# lento-session
Per-song session model and store: JSON, atomic writes, corruption recovery, schema versioning. Package `lento-session`. Depends on serde/serde_json/blake3. Also song identity: `fast_id`, path index, relink, recent files.

## Summary
Per-song session model and store: JSON, atomic writes, corruption recovery, schema versioning, plus song identity (`fast_id`, path index, relink, recent files).
- `Store::new(dir)` / `from_env()`; `open(key) -> Opened { session, status }`, `save(key, &Session)`, `peek(key)` (read-only).
- `Store::lookup(song) -> Lookup::{Found, RelinkCandidate, Fresh}`, `save_for(song, key, &Session)`, `relink`, `recent()` / `touch_recent`.
- `Session`: playback, EQ, loops, markers, tempo grid, practice, trainer, playlist; `Session::restore(duration) -> Restore` clamps stored values.
- `Session.stems: StemMix` (additive field; `CURRENT_VERSION` stays 1, no migration): per-stem gain/mute/solo by stem name and named presets; see `## Stem mix`.
- Pure model operations on `Session`: `save_loop`, `recall_loop`, `recall_slot`, `step_loop`, `add_marker`, `next_marker`, `set_tempo_grid`, `reset_song`, `export_loops_json` / `import_loops_json`.
- Tempo grid source (M7-07, additive `tempo.source`: only `"auto"` is written, absent = manual, so v1 files save unchanged; `"manual"` reads as manual): `set_tempo_grid` clears it, `set_auto_tempo_grid(&g) -> bool` stores an analysed grid only when there is none or an auto one, `tempo_is_auto()`.
- `Autosave` (`changed`, `due`, `saved`): the caller passes the clock.
- Times are seconds of the original song. Every struct has a flattened `extra`, so unknown fields round-trip.
- `save` is synchronous file I/O (atomic temp file and rename): call it from a worker thread in a GUI.
- A file that does not parse is renamed `.corrupt-<time>` and `Status::Recovered` is returned (show a warning).
- A `version` newer than `CURRENT_VERSION` opens `Status::ReadOnly`; `save` then returns `SessionError::ReadOnly`.
- Keys are ASCII alphanumeric, `-` or `_`, at least 2 chars (use a hex digest, not `b3f:...`).
- Store dir: `LENTO_SESSION_DIR`, else `$XDG_DATA_HOME/lento/sessions`. `index.json` and `recent.json` are last-writer-wins.
- Explicit CLI speed/pitch flags win over a stored session (config precedence).
- Depends on: serde, serde_json, blake3, `lento-types`. Used by: control, CLI, GUI.

## API
```rust
pub const FORMAT: &str = "lento-session"; pub const CURRENT_VERSION: u32 = 1;
pub struct Session { format, version, id: Identity, media: Media, playback: Playback, eq: Eq,
    temp_loop: Option<Loop>, loops: Vec<Loop>, active_loop: Option<String>, markers: Vec<Marker>,
    tempo: Option<TempoGrid>, practice: Practice, trainer: Trainer, position_s, start_point_s,
    notes, updated: Option<String>, extra: Extra }   // Default = 100%, no loops
pub struct Store;   // Store::new(dir), Store::from_env() -> Option<Store>, dir()
Store::path_for(&self, key: &str) -> Result<PathBuf, SessionError>      // <dir>/<hh>/<key>.json
Store::open(&self, key: &str) -> Result<Opened, SessionError>           // Opened { session, status }
Store::save(&self, key: &str, s: &Session) -> Result<(), SessionError>
pub fn fast_id(path: &Path) -> io::Result<String>   // hex BLAKE3: first MiB + last MiB + size LE u64; <= 2 MiB whole
Store::lookup(&self, song: &Path) -> Result<Lookup, SessionError>
enum Lookup { Found{key}, RelinkCandidate{key, old_key}, Fresh{key} }  // key = song's fast_id; CLI/GUI decide on relink
Store::save_for(&self, song, key, &Session)   // also sets id.fast_id/size, media.last_path; updates <dir>/index.json (canonical path -> key)
Store::relink(&self, song, old_key, new_key)        // moves the session file, repoints index; AlreadyExists if target has one
Store::{recent(), touch_recent(song, title), remove_recent(path), clear_recent()}  // <dir>/recent.json, newest first, max 20 (RECENT_MAX); Recent{path,title,opened,missing}
enum Status { Loaded, Fresh, Recovered(PathBuf), ReadOnly, Corrupt /*peek only*/ }
Store::peek(&self, key) -> Result<Opened, _>   // read-only open: no corrupt-file rename, no temp cleanup; unparsable = Status::Corrupt
pub fn session_dir_from_env(env: impl Fn(&str) -> Option<String>) -> Option<PathBuf>
```

## Invariants and gotchas
- `Practice.gap_s` is always seconds; a beat gap also stores `gap_unit: "beats"` + `gap_beats` (additive, no version bump; absent = seconds). `Practice::{gap_in_beats() -> Option<f64>, set_gap(secs, beats: Option<f64>)}`.
- Times are seconds of the original song. Every struct has `#[serde(flatten)] extra`, so unknown fields round-trip.
- Dir: `LENTO_SESSION_DIR`, else `$XDG_DATA_HOME/lento/sessions` (absolute, non-empty only), else `~/.local/share/lento/sessions`. Tests pass a temp dir to `Store::new`.
- `save` stamps `updated` (RFC 3339 UTC), writes a unique `.<key>.<pid>.<n>.tmp`, `sync_all`, renames, and removes the temp on error. `open` deletes this key's temps older than 1 h.
- Unparsable file or wrong `format`: renamed `<key>.json.corrupt-<unix-secs>[-<n>]` (hard link + remove, re-checked first), defaults returned with `Status::Recovered` (show a warning).
- `version` greater than current: `Status::ReadOnly`; `save` returns `SessionError::ReadOnly` and leaves the file untouched. Any `version` above current counts as newer. Lower versions go through the crate-private `migrate`. The read-only check and the rename are not atomic across processes.
- Keys are ASCII alphanumeric, `-` or `_`, at least 2 chars (use a hex digest, not `b3f:...`).
- Loop/marker/tempo structs are local for now; M2-06 maps them to `lento-types`.
- `index.json` and `recent.json` live in the store dir, written with the same atomic scheme; unparsable ones read as empty. Sidecar mode is not implemented.
- `index.json` and `recent.json` are read-modify-write with no lock: across processes the last writer wins, and a lost update is harmless (the index is a fallback, the list is a convenience). `save_for` drops index entries whose session file is gone.
- Non-UTF-8 song paths are not indexed or listed (no `last_path` either). `relink(song, old_key, new_key)` hard-links then removes, so it never overwrites, and rewrites `id`/`media` via `save_for`.

## Model operations (M2-06, `ops.rs`, pure, no I/O)
Methods on `Session`; durations are passed in as seconds. Types are mapped to `lento-types` here only.
```rust
save_loop(a, b, duration, name: Option<&str>, speed: Option<f64>, beat_timed) -> id   // A/B via LoopRegion::new; default name = marker at/before A else "Loop N"
assign_slot(id, Option<u8>) -> bool; recall_loop(id, dur) / recall_slot(1..=9, dur) -> Option<Recalled>  // sets active_loop
Recalled { region: Clamped<LoopRegion>, speed: Option<f64>, beat_timed, pre_roll_s, pitch_semitones: Option<i32>, cents: Option<i32>, eq: Option<Eq> }  // pitch/cents/eq Some only with loop_owns_settings on (LOOP-020 AC4)
capture_loop_settings(id) -> bool  // store current pitch, cents, EQ in the loop; save_loop calls it when loop_owns_settings is on
step_loop(forward, from_a, dur) -> Option<(id, Recalled)>  // next/prev named loop in time order (A, then B), wraps; relative to the active loop, else to from_a (LOOP-020 AC6); sets active_loop
clear_active_loop(); rename_loop(id, name) -> Result<bool, ParseError>; delete_loop(id) -> bool
add_marker(t, dur, label: Option<&str>) -> id; rename_marker; move_marker(id, t, dur); delete_marker; set_marker_color(id, Option<"#rrggbb">)
next_marker(pos) / prev_marker(pos) -> Option<f64>; marker_number(1..=9) -> Option<f64>; Session::marker_to_types(&Marker)
tempo_grid() -> Option<(Clamped<types::TempoGrid>, snap)>; set_tempo_grid(&types::TempoGrid, snap) /* keeps TempoGrid.snap_unit: Option<String> "beat"|"bar", None = beat */; clear_tempo_grid()
parse_color(&str) -> Option<u32>; format_color(u32) -> String   // top byte masked
```
- New `Loop.beat_timed` field; the stored speed is `Loop.speed_override` (ratio). A beat-timed loop keeps its exact A/B when the grid changes.
- Slots: save takes the lowest free slot 1..=9 (none if all taken); `assign_slot` steals a taken slot from its holder.
- `prev_marker` skips a marker if `pos` is within 0.5 s after it (inclusive) or at it. Markers stay sorted (stable); times clamp to `[0, duration]`.
- Marker colour is stored as a normalised lowercase `#rrggbb` string; `extra` survives all ops.
- Navigation (`next_marker`, `prev_marker`, `marker_number`) and the default loop name do not rely on marker order; `normalize()` sorts after `Store::open`.
- Ids (`loopN`, `mN`) and default labels ("Loop N", "Marker N") use max suffix + 1 (only the id of the highest-numbered item can come back after deleting it).
- `marker_to_types` turns a bad stored colour into `None`; `#RGB` is rejected on purpose; `set_marker_color` returns `ParseError`.
- Recall AC3 (looping on, playhead to A, speed restore) is the caller's job.

## Restore and autosave (M2-10, `restore.rs`, `autosave.rs`, pure, types only)
```rust
Session::restore(&self, duration: f64) -> Restore   // Restore { speed: Speed, pitch: Pitch, loop_: Option<RestoredLoop{region, enabled, beat_timed}>, grid: Option<TempoGrid>, snap, position_s, warnings: Vec<String> }
Autosave::new(); .changed(now_s); .dirty(); .due(now_s); .saved()   // QUIET_S = 1.0 after the last change, MAX_WAIT_S = 5.0 after the first; caller passes the clock
```
- `restore` takes the temporary loop, else the active named loop; out-of-range loop, grid, speed, pitch or position are clamped with one warning each (SPEC-SESS-020 AC4). Each frontend maps `Restore` to its own engine commands; the CLI does it in `apps/cli/src/play/mod.rs` (`restore`, `autosave_tick`).
- Explicit CLI speed/pitch flags win over the stored session (config precedence); `Store::save` is synchronous file I/O, so a GUI should call it from a worker thread. `Autosave::failed(now)` schedules a retry after `MAX_WAIT_S`. An unknown duration (`<= 0` or NaN) clamps nothing in `restore`; a stored position within 0.5 s of the end restores as 0.

## v1 fields, reset, loop packs, playlists (M4-07, additive, no version bump)
- `Playback { balance (-100..100), channel_mode: ChannelMode, rewind_on_stop_s, formant: bool (M4-25, serde default true (owner, 2026-12-03)) }`; `ChannelMode { Stereo, Left, Right, Mono, Swap, Invert }` is session's own serde enum (lowercase names; map to `dsp` in `engine`). `Eq { bypass, preamp_db, bands }` already existed.
- `Loop` gains `pitch_semitones, cents, eq: Option<Eq>` (used when `Session.loop_owns_settings`), `trainer: Option<Trainer>`, `trainer_reached`, `personal_best`. `Session` gains `loop_owns_settings` and `playlist: Playlist`. All have serde defaults; old files load unchanged.
- `Session::reset_song()` resets speed, pitch, cents, volume, balance, channel mode, EQ; keeps loops, markers, rewind. `Store::delete` removes a whole session (below).

## Delete (M4-27)
- `Store::delete(key) -> Result<bool, SessionError>`: removes the session file and its path-index entries; `false` if there was none. `lento_control::session::SessionCtx::delete()` wraps it for all targets (song, key, file). Used by `lento session reset FILE --all`.
- `Session::export_loops_json() -> String`, `import_loops_json(&str) -> Result<(loops, markers), serde_json::Error>` (`LOOPS_FORMAT = "lento-loops"`). Import appends with fresh ids, no slots, loops off; loops with non-finite or empty A/B and non-finite markers are dropped (not counted); wrong format = error, session untouched.
- `Playlist { name, tracks: Vec<Track{path, key, title, missing}>, auto_advance (default true), loop_playlist }`: `add, remove, reorder(from, to), next_after(i), refresh_missing()`; `from_m3u(bytes, base)`, `to_m3u(base, utf8)`, `load_m3u(file)`, `save_m3u(file)` (`.m3u8` = UTF-8, else Latin-1 with `?`). Reads handle BOM, CR/CRLF, comments, `#EXTINF` titles, Latin-1 fallback; URLs skipped; missing files kept with `missing = true` (not serialised). Writes relative paths when they share more than the root with the playlist dir.

## Stem mix
SPEC-DSP-041 AC4/AC7. Stems are keyed by name (any string; never assume four). Additive serde-default field, so old files load unchanged and unknown fields round-trip (`extra` on each struct).
```rust
pub struct StemMix { model: Option<String>, stems: Vec<StemSetting>, presets: Vec<StemPreset>, extra }
pub struct StemSetting { name, gain_db: f32, mute: bool, solo: bool, extra }   // -inf is stored as mute
pub struct StemPreset { name, stems: Vec<StemSetting>, extra }                 // only the stems it names
StemMix::{get, set_gain, set_mute, set_solo, any_solo(model_stems)}   // set_gain clamps to [GAIN_MIN_DB -60, GAIN_MAX_DB +6]; -inf mutes
save_preset(&mut StemMix, name) -> bool; apply_preset(&mut StemMix, &StemPreset); delete_preset(&mut StemMix, name) -> bool
builtin_presets(stem_names: &[&str]) -> Vec<StemPreset>  // "no bass", "bass only", "no drums", "drums + bass"; only those whose names exist
Session::restore -> Restore.stems: Vec<RestoredStem{name, gain_db, mute, solo}>   // gains clamped, one warning per clamp
```
- `apply_preset` makes stems the preset does not name neutral (0 dB, unmuted, no solo). Built-ins are not stored; apply them from `builtin_presets`.
- A stem or solo flag whose name is not in the current model is kept in the file but ignored: use `any_solo(model_stems)`, not a raw scan, so a stale solo does not silence the mix.
