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
