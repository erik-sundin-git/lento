// SPDX-License-Identifier: GPL-3.0-or-later
//! Application configuration and XDG paths (`SPEC-CLI-030`).
//!
//! Per-run settings are kept as separate [`Layer`]s (file, environment,
//! flags) and combined by [`Config::resolve`], which also takes the per-song
//! session layer, in the precedence of the spec README:
//! flag > env > session > file > built-in default.

mod file;
mod writer;

pub use writer::{Edit, EditValue, write_edits};

use lento_types::{Pitch, Quality, RangeWarning, Speed};
use std::{collections::BTreeMap, fmt, io, path::PathBuf};
use toml::Table;

/// Where the config file and the session store live by default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    /// `$XDG_CONFIG_HOME/lento/config.toml` on Linux.
    pub config_file: PathBuf,
    /// `$XDG_DATA_HOME/lento/sessions` on Linux.
    pub session_dir: PathBuf,
}

impl Paths {
    /// The platform paths, or `None` when no home directory is known.
    pub fn system() -> Option<Paths> {
        let dirs = directories::ProjectDirs::from("", "", "lento")?;
        // Data from before the rename to Lento (M4-R) moves over once.
        adopt_legacy_dir(dirs.config_dir());
        adopt_legacy_dir(dirs.data_dir());
        Some(Paths {
            config_file: dirs.config_dir().join("config.toml"),
            session_dir: dirs.data_dir().join("sessions"),
        })
    }
}

/// Moves `<parent>/slowdown` to `dir` (`<parent>/lento`) once, when only the old one
/// exists: data from before the rename to Lento (M4-R). Errors leave both untouched.
pub fn adopt_legacy_dir(dir: &std::path::Path) {
    let Some(old) = dir.parent().map(|p| p.join("slowdown")) else {
        return;
    };
    if !dir.exists() && old.is_dir() {
        let _ = std::fs::rename(&old, dir);
    }
}

/// One layer of per-run settings; `None` means "not set in this layer".
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Layer {
    /// Speed (`[defaults] speed`, `--speed`).
    pub speed: Option<Speed>,
    /// Pitch (`[defaults] pitch`, `--pitch`).
    pub pitch: Option<Pitch>,
    /// Quality (`[defaults] quality`, `--quality`).
    pub quality: Option<Quality>,
    /// Output device (`[audio] device`, `LENTO_DEVICE`, `--device`).
    pub device: Option<String>,
}

/// The layer an effective setting came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The built-in default.
    Default,
    /// The config file.
    File,
    /// The per-song session.
    Session,
    /// An environment variable.
    Env,
    /// A command-line flag.
    Flag,
}

/// An effective value and where it came from.
#[derive(Debug, Clone, PartialEq)]
pub struct Setting<T> {
    /// The value.
    pub value: T,
    /// The layer that set it.
    pub source: Source,
}

/// The effective per-run settings, from [`Config::resolve`].
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// Speed.
    pub speed: Setting<Speed>,
    /// Pitch.
    pub pitch: Setting<Pitch>,
    /// Quality.
    pub quality: Setting<Quality>,
    /// Output device; `None` means the system default.
    pub device: Setting<Option<String>>,
}

/// The `[render]` section. Values are checked by the render front end.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Render {
    /// `bits`: `16`, `24` or `32f`.
    pub bits: Option<String>,
    /// `dither`: `tpdf` or `none`.
    pub dither: Option<String>,
}

/// The `[gui]` section.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Gui {
    /// `playhead_offset_ms`: manual output offset for the drawn playhead, -500..=500
    /// (`SPEC-PLAY-012` AC2). Out-of-range values are clamped with a warning.
    pub playhead_offset_ms: Option<i32>,
    /// `theme`: `system`, `dark`, `light` or `high-contrast`.
    pub theme: Option<String>,
    /// `ui_scale` as a factor, 0.75..=2.0.
    pub ui_scale: Option<f64>,
    /// `style`: the Qt Quick Controls style of the Qt GUI (`auto` or `None`: `org.kde.desktop`
    /// when installed, else `Fusion`; or a style name such as `Fusion`). Unchecked string.
    pub style: Option<String>,
    /// `sidebar` and `drawer`: `open` or `closed` (M4-14). `drawer_tab`: `loops`, `eq`,
    /// `trainer` or `export`. Unchecked strings; the window ignores values it does not know.
    pub sidebar: Option<String>,
    pub drawer: Option<String>,
    pub drawer_tab: Option<String>,
    /// `trainer_strip`: `shown` or `hidden` (M4-30). Unset means shown.
    pub trainer_strip: Option<String>,
    /// `language`: `auto` (default, from the locale environment), `en` or `sv` (ADR 0010).
    /// `None` means `auto`.
    pub language: Option<String>,
    /// `first_run_hint`: `false` once the first-run hint is dismissed for good (M6-14).
    /// `None` means not dismissed (the hint shows).
    pub first_run_hint: Option<bool>,
    /// `sidebar_width` and `drawer_width` in logical px (M7-13); the window clamps them.
    pub sidebar_width: Option<f64>,
    pub drawer_width: Option<f64>,
}

/// The `[practice]` section: defaults for new songs.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Practice {
    /// `crossfade_ms`: loop wrap crossfade, 5..=20.
    pub crossfade_ms: Option<f64>,
    /// `nudge_ms`: the fine nudge step, 1..=1000.
    pub nudge_ms: Option<u32>,
    /// `pre_roll`: seconds before A, 0..=10.
    pub pre_roll: Option<f64>,
    /// `count_in`: clicks, 0..=8 (0: off).
    pub count_in: Option<u8>,
}

/// The `[playback]` section: defaults for every song.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Playback {
    /// `rewind_on_stop`: seconds to go back when playback stops, 0..=60 (0: off;
    /// `SPEC-PLAY-010` AC3). A song's own value in its session wins.
    pub rewind_on_stop: Option<f64>,
}

/// The loaded configuration, with each settings layer kept apart.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// `[defaults]` and `[audio]` from the config file.
    pub file: Layer,
    /// `LENTO_*` environment variables.
    pub env: Layer,
    /// Command-line flags.
    pub flags: Layer,
    /// `[render]`.
    pub render: Render,
    /// The `[gui]` section.
    pub gui: Gui,
    /// The `[practice]` section.
    pub practice: Practice,
    /// The `[playback]` section.
    pub playback: Playback,
    /// `[keys]`: action name to key, used from v1.
    pub keys: BTreeMap<String, String>,
    /// `[eq.presets.NAME]` tables, used from v1.
    pub eq_presets: BTreeMap<String, Table>,
    /// The session store (`LENTO_SESSION_DIR`, else the XDG default).
    pub session_dir: PathBuf,
    /// The log filter (`LENTO_LOG`).
    pub log: Option<String>,
    /// The config file that was read, if any.
    pub source: Option<PathBuf>,
}

/// A user EQ preset read from `[eq.presets.<name>]` (SPEC-DSP-012 AC2).
#[derive(Debug, Clone, PartialEq)]
pub struct EqPresetCfg {
    /// Display name (`name`, else the table name).
    pub name: String,
    /// Preamp in dB (`preamp_db`, default 0).
    pub preamp_db: f32,
    /// The ten band gains in dB (`bands`).
    pub bands: [f32; 10],
}

impl Config {
    /// The typed EQ preset `[eq.presets.<key>]`: numbered slots are `"1"` to `"10"`, other
    /// keys are named presets. `None` when missing or when `bands` is not ten numbers.
    pub fn eq_preset(&self, key: &str) -> Option<EqPresetCfg> {
        let t = self.eq_presets.get(key)?;
        let num = |v: &toml::Value| v.as_float().or_else(|| v.as_integer().map(|i| i as f64));
        let list = t.get("bands")?.as_array()?;
        let vals: Vec<f32> = list.iter().filter_map(num).map(|f| f as f32).collect();
        let bands: [f32; 10] = vals.try_into().ok().filter(|_| list.len() == 10)?;
        Some(EqPresetCfg {
            name: t
                .get("name")
                .and_then(toml::Value::as_str)
                .unwrap_or(key)
                .to_owned(),
            preamp_db: t.get("preamp_db").and_then(num).unwrap_or(0.0) as f32,
            bands,
        })
    }

    /// The playhead output offset in ms (`[gui] playhead_offset_ms`), 0 when unset.
    pub fn playhead_offset_ms(&self) -> i32 {
        self.gui.playhead_offset_ms.unwrap_or(0)
    }

    /// Combines the layers: flag > env > `session` > file > built-in default.
    pub fn resolve(&self, session: Option<&Layer>) -> Settings {
        let none = Layer::default();
        let layers = [
            (Source::File, &self.file),
            (Source::Session, session.unwrap_or(&none)),
            (Source::Env, &self.env),
            (Source::Flag, &self.flags),
        ];
        Settings {
            speed: pick(&layers, Speed::default(), |l| l.speed),
            pitch: pick(&layers, Pitch::default(), |l| l.pitch),
            quality: pick(&layers, Quality::default(), |l| l.quality),
            device: pick(&layers, None, |l| l.device.clone().map(Some)),
        }
    }
}

/// The value from the highest layer that sets it, else `default`.
fn pick<T>(
    layers: &[(Source, &Layer)],
    default: T,
    get: impl Fn(&Layer) -> Option<T>,
) -> Setting<T> {
    let found = layers.iter().rev().find_map(|(source, l)| {
        get(l).map(|value| Setting {
            value,
            source: *source,
        })
    });
    found.unwrap_or(Setting {
        value: default,
        source: Source::Default,
    })
}

/// Command-line input to [`load`].
#[derive(Debug, Clone, Default)]
pub struct Overrides {
    /// `--config PATH`.
    pub config: Option<PathBuf>,
    /// `--speed`, `--pitch`, `--quality`, `--device`.
    pub flags: Layer,
}

/// A problem that does not stop loading.
#[derive(Debug, Clone, PartialEq)]
pub enum Warning {
    /// A key or section this version does not know (`SPEC-CLI-030` AC3).
    UnknownKey(String),
    /// A known key has a bad value; the default is used instead.
    Invalid(String, String),
    /// A value was out of range and was clamped.
    Clamped(String, RangeWarning),
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Warning::UnknownKey(key) => write!(f, "config: unknown key `{key}` ignored"),
            Warning::Invalid(key, why) => write!(f, "config `{key}` ignored: {why}"),
            Warning::Clamped(key, w) => write!(f, "config `{key}`: {w}"),
        }
    }
}

/// The configuration could not be loaded.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// The file could not be read (a missing default file is not an error).
    #[error("cannot read config {}: {source}", path.display())]
    Io {
        /// The file.
        path: PathBuf,
        /// The cause.
        source: io::Error,
    },
    /// The file is not valid TOML.
    #[error("config {} is not valid TOML: {source}", path.display())]
    Toml {
        /// The file.
        path: PathBuf,
        /// The cause.
        source: Box<toml::de::Error>,
    },
    /// The file could not be updated (it is not valid TOML, or a section is not a table).
    #[error("cannot update config {}: {why}", path.display())]
    Write {
        /// The file.
        path: PathBuf,
        /// The cause.
        why: String,
    },
    /// No home directory, and a default path was needed.
    #[error("cannot find the home directory for the config paths")]
    NoHome,
}

/// The result of loading: the configuration and any warnings to report.
#[derive(Debug, Clone)]
pub struct Loaded {
    /// The configuration.
    pub config: Config,
    /// Warnings to show the user.
    pub warnings: Vec<Warning>,
}

/// Loads with the platform paths and the process environment.
pub fn load(flags: &Overrides) -> Result<Loaded, ConfigError> {
    load_with(flags, Paths::system().as_ref(), |k| std::env::var(k).ok())
}

/// Loads with the given default paths and environment lookup. `paths` is
/// only needed when the config file or session directory is not given.
pub fn load_with(
    flags: &Overrides,
    paths: Option<&Paths>,
    env: impl Fn(&str) -> Option<String>,
) -> Result<Loaded, ConfigError> {
    let env = |k: &str| env(k).filter(|v| !v.is_empty());
    let mut warnings = Vec::new();
    let session_dir = env("LENTO_SESSION_DIR").map(PathBuf::from);
    let session_dir = session_dir.or_else(|| paths.map(|p| p.session_dir.clone()));
    let mut config = Config {
        file: Layer::default(),
        env: Layer {
            device: env("LENTO_DEVICE"),
            ..Layer::default()
        },
        flags: flags.flags.clone(),
        render: Render::default(),
        gui: Gui::default(),
        practice: Practice::default(),
        playback: Playback::default(),
        keys: BTreeMap::new(),
        eq_presets: BTreeMap::new(),
        session_dir: session_dir.ok_or(ConfigError::NoHome)?,
        log: env("LENTO_LOG"),
        source: None,
    };

    // The file: `--config` > `LENTO_CONFIG` > the default path.
    let explicit = flags.config.clone();
    let explicit = explicit.or_else(|| env("LENTO_CONFIG").map(PathBuf::from));
    let named = explicit.is_some();
    let default = || {
        paths
            .map(|p| p.config_file.clone())
            .ok_or(ConfigError::NoHome)
    };
    let path = explicit.map_or_else(default, Ok)?;
    file::read(&mut config, path, named, &mut warnings)?;
    Ok(Loaded { config, warnings })
}
