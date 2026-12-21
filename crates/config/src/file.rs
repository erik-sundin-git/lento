// SPDX-License-Identifier: GPL-3.0-or-later
//! Reading `config.toml` (`SPEC-CLI-030` AC1, AC3).
//!
//! Only unreadable files and invalid TOML are errors. Unknown keys, and
//! known keys with bad values, are warnings, so a config file written for a
//! newer version still loads.

use crate::{Config, ConfigError, Warning};
use lento_types::{Pitch, RangeWarning, Speed};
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
            "gui" => &[
                "playhead_offset_ms",
                "theme",
                "ui_scale",
                "style",
                "sidebar",
                "drawer",
                "drawer_tab",
                "trainer_strip",
                "language",
                "first_run_hint",
                "sidebar_width",
                "drawer_width",
            ],
            "practice" => &["crossfade_ms", "nudge_ms", "pre_roll", "count_in"],
            "playback" => &["rewind_on_stop"],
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
        Value::Boolean(b) => b.to_string(),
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
        "theme" => config.gui.theme = Some(text),
        "language" => config.gui.language = Some(text),
        "style" => config.gui.style = Some(text),
        "sidebar" => config.gui.sidebar = Some(text),
        "drawer" => config.gui.drawer = Some(text),
        "drawer_tab" => config.gui.drawer_tab = Some(text),
        "trainer_strip" => config.gui.trainer_strip = Some(text),
        "first_run_hint" => match value {
            Value::Boolean(b) => config.gui.first_run_hint = Some(*b),
            _ => return Err("expected true or false".into()),
        },
        "sidebar_width" | "drawer_width" => {
            let v: f64 = text.parse().map_err(|_| "expected a number".to_string())?;
            let v = Some(clamped(v, 100.0, 2000.0, dotted, warnings));
            if key == "sidebar_width" {
                config.gui.sidebar_width = v;
            } else {
                config.gui.drawer_width = v;
            }
        }
        "ui_scale" => {
            let v: f64 = text.parse().map_err(|_| "expected a number".to_string())?;
            config.gui.ui_scale = Some(clamped(v, 0.75, 2.0, dotted, warnings));
        }
        "crossfade_ms" => {
            let v: f64 = text.parse().map_err(|_| "expected a number".to_string())?;
            config.practice.crossfade_ms = Some(clamped(v, 5.0, 20.0, dotted, warnings));
        }
        "pre_roll" => {
            let v: f64 = text.parse().map_err(|_| "expected seconds".to_string())?;
            config.practice.pre_roll = Some(clamped(v, 0.0, 10.0, dotted, warnings));
        }
        "nudge_ms" | "count_in" => {
            let v: u32 = text
                .parse()
                .map_err(|_| "expected a whole number".to_string())?;
            if key == "nudge_ms" {
                config.practice.nudge_ms = Some(v.clamp(1, 1000));
            } else {
                config.practice.count_in = Some(v.min(8) as u8);
            }
        }
        "rewind_on_stop" => {
            let v: f64 = text.parse().map_err(|_| "expected seconds".to_string())?;
            config.playback.rewind_on_stop = Some(clamped(v, 0.0, 60.0, dotted, warnings));
        }
        "bits" => config.render.bits = Some(text),
        _ => config.render.dither = Some(text),
    }
    Ok(())
}

/// `v` limited to `lo..=hi`, with a warning when it moved (NaN becomes `lo`).
fn clamped(v: f64, lo: f64, hi: f64, dotted: &str, warnings: &mut Vec<Warning>) -> f64 {
    let c = if v.is_nan() { lo } else { v.clamp(lo, hi) };
    if c != v {
        warnings.push(Warning::Invalid(
            dotted.to_owned(),
            format!("clamped to {lo}..={hi}"),
        ));
    }
    c
}

/// `value` as a table, or a warning naming `key`.
fn table<'a>(value: &'a Value, key: &str, warnings: &mut Vec<Warning>) -> Option<&'a Table> {
    let t = value.as_table();
    if t.is_none() {
        warnings.push(Warning::Invalid(key.to_owned(), "expected a table".into()));
    }
    t
}
