// SPDX-License-Identifier: GPL-3.0-or-later
//! Application configuration and XDG paths (`SPEC-CLI-030`).
//!
//! Layers, lowest first: built-in defaults, `config.toml`, `SLOWDOWN_*`
//! environment variables, command-line flags. The per-song session sits
//! between the file and the environment (spec README); the session crate
//! applies it, and no MVP environment variable overlaps a session setting.

mod file;

use slowdown_types::{ParseError, Pitch, Quality, RangeWarning, Speed};
use std::{collections::BTreeMap, fmt, io, path::PathBuf};
use toml::Table;

/// Where the config file and the session store live by default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Paths {
    /// `$XDG_CONFIG_HOME/slowdown/config.toml` on Linux.
    pub config_file: PathBuf,
    /// `$XDG_DATA_HOME/slowdown/sessions` on Linux.
    pub session_dir: PathBuf,
}

impl Paths {
    /// The platform paths, or `None` when no home directory is known.
    pub fn system() -> Option<Paths> {
        let dirs = directories::ProjectDirs::from("", "", "slowdown")?;
        Some(Paths {
            config_file: dirs.config_dir().join("config.toml"),
            session_dir: dirs.data_dir().join("sessions"),
        })
    }
}

/// The `[defaults]` section: processing settings for a song without a session.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Defaults {
    /// `speed`, e.g. `"70%"` or `0.7`.
    pub speed: Speed,
    /// `pitch`, e.g. `"-2st+15c"` or `-2`.
    pub pitch: Pitch,
    /// `quality`: `best`, `balanced` or `fast`.
    pub quality: Quality,
}

/// The `[audio]` section.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Audio {
    /// `device`: the output device name; `None` means the system default.
    pub device: Option<String>,
}

/// The `[render]` section. Values are checked by the render front end.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Render {
    /// `bits`: `16`, `24` or `32f`.
    pub bits: Option<String>,
    /// `dither`: `tpdf` or `none`.
    pub dither: Option<String>,
}

/// The effective configuration after all layers are applied.
#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    /// `[defaults]`.
    pub defaults: Defaults,
    /// `[audio]`.
    pub audio: Audio,
    /// `[render]`.
    pub render: Render,
    /// `[keys]`: action name to key, used from v1.
    pub keys: BTreeMap<String, String>,
    /// `[eq.presets.NAME]` tables, used from v1.
    pub eq_presets: BTreeMap<String, Table>,
    /// The session store (`SLOWDOWN_SESSION_DIR`).
    pub session_dir: PathBuf,
    /// The log filter (`SLOWDOWN_LOG`).
    pub log: Option<String>,
    /// The config file that was read, if any.
    pub source: Option<PathBuf>,
}

/// Values given on the command line; `Some` wins over every other layer.
#[derive(Debug, Clone, Default)]
pub struct Overrides {
    /// `--config PATH`.
    pub config: Option<PathBuf>,
    /// `--speed`.
    pub speed: Option<Speed>,
    /// `--pitch`.
    pub pitch: Option<Pitch>,
    /// `--quality`.
    pub quality: Option<Quality>,
    /// `--device`.
    pub device: Option<String>,
}

/// A problem that does not stop loading.
#[derive(Debug, Clone, PartialEq)]
pub enum Warning {
    /// A key or section this version does not know (`SPEC-CLI-030` AC3).
    UnknownKey(String),
    /// A value was out of range and was clamped.
    Clamped(String, RangeWarning),
}

impl fmt::Display for Warning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Warning::UnknownKey(key) => write!(f, "config: unknown key `{key}` ignored"),
            Warning::Clamped(key, w) => write!(f, "config `{key}`: {w}"),
        }
    }
}

/// The configuration could not be loaded.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// The file could not be read.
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
    /// A known key has a value of the wrong type.
    #[error("config `{key}` must be {expected}")]
    Type {
        /// The dotted key.
        key: String,
        /// What was expected, e.g. `"a string"`.
        expected: &'static str,
    },
    /// A known key has a value that does not parse.
    #[error("config `{key}`: {source}")]
    Value {
        /// The dotted key.
        key: String,
        /// The cause.
        source: ParseError,
    },
    /// No home directory, so there are no default paths.
    #[error("cannot find the home directory for the config paths")]
    NoHome,
}

/// The result of loading: the configuration and any warnings to report.
#[derive(Debug, Clone)]
pub struct Loaded {
    /// The effective configuration.
    pub config: Config,
    /// Warnings to show the user.
    pub warnings: Vec<Warning>,
}

/// Loads with the platform paths and the process environment.
pub fn load(flags: &Overrides) -> Result<Loaded, ConfigError> {
    let paths = Paths::system().ok_or(ConfigError::NoHome)?;
    load_with(flags, &paths, |k| std::env::var(k).ok())
}

/// Loads with the given default paths and environment lookup.
pub fn load_with(
    flags: &Overrides,
    paths: &Paths,
    env: impl Fn(&str) -> Option<String>,
) -> Result<Loaded, ConfigError> {
    let env = |k: &str| env(k).filter(|v| !v.is_empty());
    let mut warnings = Vec::new();
    let mut config = Config {
        defaults: Defaults::default(),
        audio: Audio::default(),
        render: Render::default(),
        keys: BTreeMap::new(),
        eq_presets: BTreeMap::new(),
        session_dir: paths.session_dir.clone(),
        log: None,
        source: None,
    };

    // The file: `--config` > `SLOWDOWN_CONFIG` > the default path.
    let explicit = flags.config.clone();
    let explicit = explicit.or_else(|| env("SLOWDOWN_CONFIG").map(PathBuf::from));
    let named = explicit.is_some();
    let path = explicit.unwrap_or_else(|| paths.config_file.clone());
    file::read(&mut config, path, named, &mut warnings)?;

    if let Some(v) = env("SLOWDOWN_DEVICE") {
        config.audio.device = Some(v);
    }
    if let Some(v) = env("SLOWDOWN_SESSION_DIR") {
        config.session_dir = PathBuf::from(v);
    }
    config.log = env("SLOWDOWN_LOG");

    let d = &mut config.defaults;
    d.speed = flags.speed.unwrap_or(d.speed);
    d.pitch = flags.pitch.unwrap_or(d.pitch);
    d.quality = flags.quality.unwrap_or(d.quality);
    if let Some(v) = &flags.device {
        config.audio.device = Some(v.clone());
    }
    Ok(Loaded { config, warnings })
}
