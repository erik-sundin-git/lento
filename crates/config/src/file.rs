// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading `config.toml` (`SPEC-CLI-030` AC1, AC3).

use crate::{Config, ConfigError, Warning};
use slowdown_types::{Pitch, RangeWarning, Speed};
use std::{fs, io, path::PathBuf};
use toml::{Table, Value};

/// Reads `path` into `config`. A missing file is fine unless it was named explicitly.
pub(crate) fn read(
    config: &mut Config,
    path: PathBuf,
    explicit: bool,
    warnings: &mut Vec<Warning>,
) -> Result<(), ConfigError> {
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound && !explicit => return Ok(()),
        Err(source) => return Err(ConfigError::Io { path, source }),
    };
    let root = text.parse::<Table>().map_err(|e| ConfigError::Toml {
        path: path.clone(),
        source: Box::new(e),
    })?;
    apply(config, &root, warnings)?;
    config.source = Some(path);
    Ok(())
}

/// Reads the known keys of `root` into `config` and warns about the rest.
fn apply(
    config: &mut Config,
    root: &Table,
    warnings: &mut Vec<Warning>,
) -> Result<(), ConfigError> {
    for (name, value) in root {
        let known: &[&str] = match name.as_str() {
            "defaults" => &["speed", "pitch", "quality"],
            "audio" => &["device"],
            "render" => &["bits", "dither"],
            "keys" | "eq" => &[],
            _ => {
                warnings.push(Warning::UnknownKey(name.clone()));
                continue;
            }
        };
        for (key, value) in table(value, name)? {
            let dotted = format!("{name}.{key}");
            let text = match (name.as_str(), key.as_str()) {
                ("keys", _) => {
                    let v = value
                        .as_str()
                        .ok_or_else(|| type_err(&dotted, "a string"))?;
                    config.keys.insert(key.clone(), v.to_owned());
                    continue;
                }
                ("eq", "presets") => {
                    for (preset, body) in table(value, &dotted)? {
                        let body = table(body, &format!("{dotted}.{preset}"))?;
                        config.eq_presets.insert(preset.clone(), body.clone());
                    }
                    continue;
                }
                _ if known.contains(&key.as_str()) => scalar(value, &dotted)?,
                _ => {
                    warnings.push(Warning::UnknownKey(dotted));
                    continue;
                }
            };
            let bad = |source| ConfigError::Value {
                key: dotted.clone(),
                source,
            };
            let mut clamp = |w: Option<RangeWarning>| {
                warnings.extend(w.map(|w| Warning::Clamped(dotted.clone(), w)));
            };
            match key.as_str() {
                "speed" => {
                    let c = Speed::parse(&text).map_err(bad)?;
                    clamp(c.warning);
                    config.defaults.speed = c.value;
                }
                "pitch" => {
                    let c = Pitch::parse(&text).map_err(bad)?;
                    clamp(c.warning);
                    config.defaults.pitch = c.value;
                }
                "quality" => config.defaults.quality = text.parse().map_err(bad)?,
                "device" => config.audio.device = Some(text),
                "bits" => config.render.bits = Some(text),
                _ => config.render.dither = Some(text),
            }
        }
    }
    Ok(())
}

fn type_err(key: &str, expected: &'static str) -> ConfigError {
    ConfigError::Type {
        key: key.to_owned(),
        expected,
    }
}

fn table<'a>(value: &'a Value, key: &str) -> Result<&'a Table, ConfigError> {
    value.as_table().ok_or_else(|| type_err(key, "a table"))
}

/// A string or a number, as text for the shared value parsers.
fn scalar(value: &Value, key: &str) -> Result<String, ConfigError> {
    match value {
        Value::String(s) => Ok(s.clone()),
        Value::Integer(i) => Ok(i.to_string()),
        Value::Float(f) => Ok(f.to_string()),
        _ => Err(type_err(key, "a string or a number")),
    }
}
