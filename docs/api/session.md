# slowdown-session
Per-song session model and store: JSON, atomic writes, corruption recovery, schema versioning. Package `slowdown-session`. Depends on serde/serde_json only. Key computation (`fast_id`), path index, relink and recent files are not here yet (M2-03b).

## API
```rust
pub const FORMAT: &str = "slowdown-session"; pub const CURRENT_VERSION: u32 = 1;
pub struct Session { format, version, id: Identity, media: Media, playback: Playback, eq: Eq,
    temp_loop: Option<Loop>, loops: Vec<Loop>, active_loop: Option<String>, markers: Vec<Marker>,
    tempo: Option<TempoGrid>, practice: Practice, trainer: Trainer, position_s, start_point_s,
    notes, updated: Option<String>, extra: Extra }   // Default = 100%, no loops
pub struct Store;   // Store::new(dir), Store::from_env() -> Option<Store>, dir()
Store::path_for(&self, key: &str) -> Result<PathBuf, SessionError>      // <dir>/<hh>/<key>.json
Store::open(&self, key: &str) -> Result<Opened, SessionError>           // Opened { session, status }
Store::save(&self, key: &str, s: &Session) -> Result<(), SessionError>
enum Status { Loaded, Fresh, Recovered(PathBuf), ReadOnly }
pub fn session_dir_from_env(env: impl Fn(&str) -> Option<String>) -> Option<PathBuf>
```

## Invariants and gotchas
- Times are seconds of the original song. Every struct has `#[serde(flatten)] extra`, so unknown fields round-trip.
- Dir: `SLOWDOWN_SESSION_DIR`, else `$XDG_DATA_HOME/slowdown/sessions` (absolute, non-empty only), else `~/.local/share/slowdown/sessions`. Tests pass a temp dir to `Store::new`.
- `save` stamps `updated` (RFC 3339 UTC), writes a unique `.<key>.<pid>.<n>.tmp`, `sync_all`, renames, and removes the temp on error. `open` deletes this key's temps older than 1 h.
- Unparsable file or wrong `format`: renamed `<key>.json.corrupt-<unix-secs>[-<n>]` (hard link + remove, re-checked first), defaults returned with `Status::Recovered` (show a warning).
- `version` greater than current: `Status::ReadOnly`; `save` returns `SessionError::ReadOnly` and leaves the file untouched. Any `version` above current counts as newer. Lower versions go through the crate-private `migrate`. The read-only check and the rename are not atomic across processes.
- Keys are ASCII alphanumeric, `-` or `_`, at least 2 chars (use a hex digest, not `b3f:...`).
- Loop/marker/tempo structs are local for now; M2-06 maps them to `slowdown-types`.

## Model operations (M2-06, `ops.rs`, pure, no I/O)
Methods on `Session`; durations are passed in as seconds. Types are mapped to `slowdown-types` here only.
```rust
save_loop(a, b, duration, name: Option<&str>, speed: Option<f64>, beat_timed) -> id   // A/B via LoopRegion::new; default name = marker at/before A else "Loop N"
assign_slot(id, Option<u8>) -> bool; recall_loop(id, dur) / recall_slot(1..=9, dur) -> Option<Recalled>  // sets active_loop
Recalled { region: Clamped<LoopRegion>, speed: Option<f64>, beat_timed, pre_roll_s }
clear_active_loop(); rename_loop(id, name) -> Result<bool, ParseError>; delete_loop(id) -> bool
add_marker(t, dur, label: Option<&str>) -> id; rename_marker; move_marker(id, t, dur); delete_marker; set_marker_color(id, Option<"#rrggbb">)
next_marker(pos) / prev_marker(pos) -> Option<f64>; marker_number(1..=9) -> Option<f64>; Session::marker_to_types(&Marker)
tempo_grid() -> Option<(Clamped<types::TempoGrid>, snap)>; set_tempo_grid(&types::TempoGrid, snap); clear_tempo_grid()
parse_color(&str) -> Option<u32>; format_color(u32) -> String   // top byte masked
```
- New `Loop.beat_timed` field; the stored speed is `Loop.speed_override` (ratio). A beat-timed loop keeps its exact A/B when the grid changes.
- Slots: save takes the lowest free slot 1..=9 (none if all taken); `assign_slot` steals a taken slot from its holder.
- `prev_marker` skips a marker if `pos` is within 0.5 s after it (inclusive) or at it. Markers stay sorted (stable); times clamp to `[0, duration]`.
- Marker colour is stored as a normalised lowercase `#rrggbb` string; `extra` survives all ops.
- Navigation (`next_marker`, `prev_marker`, `marker_number`) and the default loop name do not rely on marker order; `normalize()` sorts after `Store::open`.
- Ids (`loopN`, `mN`) and default labels ("Loop N", "Marker N") use max suffix + 1, never reused after a delete.
- `marker_to_types` turns a bad stored colour into `None`; `#RGB` is rejected on purpose; `set_marker_color` returns `ParseError`.
- Recall AC3 (looping on, playhead to A, speed restore) is the caller's job.
