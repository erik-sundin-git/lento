# lento-config
Loads the TOML config file, `LENTO_*` env and CLI flag overrides as separate layers and resolves them. Package `lento-config`. Uses `lento-types`.

## Summary
Loads the TOML config file, `LENTO_*` env and CLI flags as separate layers and resolves them into settings.
- `load(&Overrides) -> Loaded { config, warnings }`; `load_with(&Overrides, Option<&Paths>, env_fn)` is the testable form (inject `Paths` and a fake env).
- `Config::resolve(session: Option<&Layer>) -> Settings`; each `Setting<T>` carries its `Source` (`Default`, `File`, `Session`, `Env`, `Flag`).
- `Layer` holds `speed`, `pitch`, `quality`, `device`; sections `Gui`, `Practice`, `Render` and `eq_presets` come from the file only.
- `Edit` + `write_edits(path, &[Edit])` change the file in place (keeps comments and unknown keys); it blocks, so call it off the UI thread.
- `Config::eq_preset(key)` reads a user EQ preset; `Edit::preset` writes one.
- Precedence: flag > env > session > file > built-in default.
- Bad or unknown keys never fail loading: they become `Warning`s and the lower layer applies. Show them.
- Env keys read: `LENTO_DEVICE`, `LENTO_SESSION_DIR`, `LENTO_LOG`, `LENTO_CONFIG`; only `device` is a settings layer from env.
- A missing default config file is fine; a missing file named with `--config` / `LENTO_CONFIG` is an error. Device `None` = system default.
- `Render` values are unchecked strings; the render front end validates them. Numeric `[gui]` and `[practice]` values are clamped with a warning.
- Depends on: `lento-types`. Used by: CLI, GUI.

## Public API (crate root)
```rust
pub struct Paths { pub config_file: PathBuf, pub session_dir: PathBuf }   // Paths::system() -> Option<Paths> (XDG)
pub struct Layer { pub speed: Option<Speed>, pub pitch: Option<Pitch>, pub quality: Option<Quality>, pub device: Option<String> } // Default
pub enum Source { Default, File, Session, Env, Flag }
pub struct Setting<T> { pub value: T, pub source: Source }
pub struct Settings { pub speed: Setting<Speed>, pub pitch: Setting<Pitch>, pub quality: Setting<Quality>, pub device: Setting<Option<String>> }
pub struct Gui { pub playhead_offset_ms: Option<i32>, pub theme: Option<String>, pub ui_scale: Option<f64>, pub style: Option<String>, pub sidebar: Option<String>, pub drawer: Option<String>, pub drawer_tab: Option<String>, pub trainer_strip: Option<String>, pub language: Option<String>, pub first_run_hint: Option<bool>, pub sidebar_width: Option<f64>, pub drawer_width: Option<f64> }   // `[gui]` (style: Qt GUI Controls style, "auto"(None)|style name, Q5) (sidebar_width/drawer_width: logical px, 100..=2000, M7-13) (first_run_hint: bool, false = dismissed, M6-14) (language: "auto"(None)|"en"|"sv", M6-07a) (trainer_strip: "shown"|"hidden", M4-30) (sidebar/drawer: "open"|"closed", drawer_tab: "loops"|"eq"|"trainer"|"export", M4-14); clamped to -500..=500 (warning); Config::playhead_offset_ms() -> i32 (0 if unset)
pub struct Practice { pub crossfade_ms: Option<f64>, pub nudge_ms: Option<u32>, pub pre_roll: Option<f64>, pub count_in: Option<u8> }   // `[practice]`; clamped 5..=20, 1..=1000, 0..=10, 0..=8 (warning); Config.practice
pub struct Playback { pub rewind_on_stop: Option<f64> }   // `[playback]` (M4-25): seconds 0..=60, clamped with a warning; Config.playback
pub struct Edit { section, key, value: EditValue::{Str,Int,Float,Bool,Remove} }  // Edit::new
pub fn write_edits(path, &[Edit]) -> Result<(), ConfigError>   // toml_edit: keeps comments/unknown keys, creates the file, tmp+rename; blocking (call off the UI thread)
pub struct Render { pub bits: Option<String>, pub dither: Option<String> }   // unchecked strings: "16"|"24"|"32f", "tpdf"|"none"
pub struct Config { pub file: Layer, pub env: Layer, pub flags: Layer, pub render: Render, pub gui: Gui,
    pub keys: BTreeMap<String,String>, pub eq_presets: BTreeMap<String, toml::Table>,
    pub session_dir: PathBuf, pub log: Option<String>, pub source: Option<PathBuf> }
Config::resolve(&self, session: Option<&Layer>) -> Settings
pub struct Overrides { pub config: Option<PathBuf>, pub flags: Layer }   // Default
pub enum Warning { UnknownKey(String), Invalid(String, String), Clamped(String, RangeWarning) }  // Display
pub enum ConfigError { Io{path,source}, Toml{path,source}, NoHome }
pub struct Loaded { pub config: Config, pub warnings: Vec<Warning> }
pub fn load(flags: &Overrides) -> Result<Loaded, ConfigError>
pub fn load_with(flags: &Overrides, paths: Option<&Paths>, env: impl Fn(&str) -> Option<String>) -> Result<Loaded, ConfigError>
```

## Invariants
- Precedence: flag > env > session > file > built-in default (`Setting::source` says which won).
- Env keys read: `LENTO_DEVICE`, `LENTO_SESSION_DIR`, `LENTO_LOG`, `LENTO_CONFIG`; empty values count as unset. Only `device` comes from env as a settings-layer value.
- Config file: `--config` > `LENTO_CONFIG` > default path. A missing default file is fine; a missing explicitly named file is an error.
- Bad or unknown keys never fail loading: they become `Warning`s (bad value -> key unset, lower layer/default applies).
- `[gui] playhead_offset_ms` is file-only (no env or flag layer); a non-integer is a warning and leaves it unset.
- Device `None` means system default.

## Gotchas
- Use `load_with` in tests (inject `Paths` in a temp dir and a fake env closure); `load` reads the real process env and XDG dirs.
- `NoHome` is returned when a default path is needed but `paths` is `None`.
- `keys` is parsed but "used from v1".
- User EQ presets (SPEC-DSP-012 AC2) live in `[eq.presets.<key>]`: `name` (string, default the key), `preamp_db` (default 0), `bands` (exactly ten numbers, dB). Numbered slots are the keys `"1"`..`"10"`; any other key is a named preset. `Config::eq_preset(key) -> Option<EqPresetCfg{name, preamp_db, bands:[f32;10]}>` reads one (`None` if missing or malformed). `Edit::preset(slot, name, preamp_db, &bands)` writes `[eq.presets.<slot>]` through `write_edits` (that table only; the rest of the file is kept). The GUI loads slots 1..10 at startup and saves a slot when it is stored; the CLI and terminal player have no preset recall yet, so named presets are only read by `eq_preset`.
- `Render` values are validated by the render front end, not here.

## Typical use
```rust
let loaded = load_with(&Overrides::default(), Some(&paths), |k| env.get(k).cloned())?;
for w in &loaded.warnings { eprintln!("{w}"); }
let s = loaded.config.resolve(session_layer.as_ref());   // Option<&Layer>
assert_eq!(s.speed.source, Source::File);
```
