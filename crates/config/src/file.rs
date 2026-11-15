// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading `config.toml` (`SPEC-CLI-030` AC1, AC3).
//!
//! Only unreadable files and invalid TOML are errors. Unknown keys, and
//! known keys with bad values, are warnings, so a config file written for a
//! newer version still loads.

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
    apply(config, &root, warnings);
    config.source = Some(path);
    Ok(())
}

/// Reads the known keys of `root` into `config` and warns about the rest.
fn apply(config: &mut Config, root: &Table, warnings: &mut Vec<Warning>) {
    for (name, value) in root {
        let known: &[&str] = match name.as_str() {
            "defaults" => &["speed", "pitch", "quality"],
            "audio" => &["device"],
            "render" => &["bits", "dither"],
            "gui" => &["playhead_offset_ms"],
            "keys" | "eq" => &[],
            _ => {
                warnings.push(Warning::UnknownKey(name.clone()));
                continue;
            }
        };
        let Some(section) = table(value, name, warnings) else {
            continue;
        };
        for (key, value) in section {
            let dotted = format!("{name}.{key}");
            match (name.as_str(), key.as_str()) {
                ("keys", _) => match value.as_str() {
                    Some(v) => drop(config.keys.insert(key.clone(), v.to_owned())),
                    None => warnings.push(Warning::Invalid(dotted, "expected a string".into())),
                },
                ("eq", "presets") => {
                    for (preset, body) in table(value, &dotted, warnings).into_iter().flatten() {
                        if let Some(body) = table(body, &format!("{dotted}.{preset}"), warnings) {
                            config.eq_presets.insert(preset.clone(), body.clone());
                        }
                    }
                }
                _ if known.contains(&key.as_str()) => {
                    if let Err(why) = set(config, key, value, &dotted, warnings) {
                        warnings.push(Warning::Invalid(dotted, why));
                    }
                }
                _ => warnings.push(Warning::UnknownKey(dotted)),
            }
        }
    }
}

/// Sets one known scalar key. On a bad value the key stays unset, so the
/// default (or a lower layer) applies.
fn set(
    config: &mut Config,
    key: &str,
    value: &Value,
    dotted: &str,
    warnings: &mut Vec<Warning>,
) -> Result<(), String> {
    let text = match value {
        Value::String(s) => s.clone(),
        Value::Integer(i) => i.to_string(),
        Value::Float(f) => f.to_string(),
        _ => return Err("expected a string or a number".into()),
    };
    let mut clamp = |w: Option<RangeWarning>| {
        warnings.extend(w.map(|w| Warning::Clamped(dotted.to_owned(), w)));
    };
    let file = &mut config.file;
    match key {
        "speed" => {
            let c = Speed::parse(&text).map_err(|e| e.to_string())?;
            clamp(c.warning);
            file.speed = Some(c.value);
        }
        "pitch" => {
            let c = Pitch::parse(&text).map_err(|e| e.to_string())?;
            clamp(c.warning);
            file.pitch = Some(c.value);
        }
        "quality" => file.quality = Some(text.parse().map_err(|e| format!("{e}"))?),
        "device" => file.device = Some(text),
        "playhead_offset_ms" => {
            let ms: i32 = match value {
                Value::Integer(i) => (*i).clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32,
                _ => return Err("expected a whole number of milliseconds".into()),
            };
            let c = ms.clamp(-500, 500);
            if c != ms {
                warnings.push(Warning::Invalid(
                    dotted.to_owned(),
                    "clamped to -500..=500 ms".into(),
                ));
            }
            config.gui.playhead_offset_ms = Some(c);
        }
        "bits" => config.render.bits = Some(text),
        _ => config.render.dither = Some(text),
    }
    Ok(())
}

/// `value` as a table, or a warning naming `key`.
fn table<'a>(value: &'a Value, key: &str, warnings: &mut Vec<Warning>) -> Option<&'a Table> {
    let t = value.as_table();
    if t.is_none() {
        warnings.push(Warning::Invalid(key.to_owned(), "expected a table".into()));
    }
    t
}
