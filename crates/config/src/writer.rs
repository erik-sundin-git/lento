// SPDX-License-Identifier: GPL-3.0-or-later
//! Writing settings back to `config.toml`, keeping comments, unknown keys and order.

use crate::ConfigError;
use std::{fs, io, path::Path};
use toml_edit::{DocumentMut, Item, Table, value};

/// A value to store.
#[derive(Debug, Clone, PartialEq)]
pub enum EditValue {
    /// A string.
    Str(String),
    /// A whole number.
    Int(i64),
    /// A real number.
    Float(f64),
    /// Remove the key.
    Remove,
}

/// One `[section] key = value` change.
#[derive(Debug, Clone, PartialEq)]
pub struct Edit {
    /// The table name, e.g. `gui`.
    pub section: &'static str,
    /// The key.
    pub key: &'static str,
    /// The new value.
    pub value: EditValue,
}

impl Edit {
    /// A change to `section.key`.
    pub fn new(section: &'static str, key: &'static str, value: EditValue) -> Self {
        Self {
            section,
            key,
            value,
        }
    }
}

/// Applies `edits` to the file at `path` (created when missing) and writes it back through a
/// temporary file and a rename. Everything the edits do not touch stays as it was. Blocking:
/// call it off the UI thread.
pub fn write_edits(path: &Path, edits: &[Edit]) -> Result<(), ConfigError> {
    let io_err = |source: io::Error| ConfigError::Io {
        path: path.to_owned(),
        source,
    };
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(io_err(e)),
    };
    let bad = |why: String| ConfigError::Write {
        path: path.to_owned(),
        why,
    };
    let mut doc = text
        .parse::<DocumentMut>()
        .map_err(|e| bad(e.to_string()))?;
    for e in edits {
        let slot = doc
            .entry(e.section)
            .or_insert_with(|| Item::Table(Table::new()));
        let Some(table) = slot.as_table_like_mut() else {
            return Err(bad(format!("`{}` is not a table", e.section)));
        };
        let new = match &e.value {
            EditValue::Remove => {
                drop(table.remove(e.key));
                continue;
            }
            EditValue::Str(s) => value(s.as_str()),
            EditValue::Int(i) => value(*i),
            EditValue::Float(f) => value(*f),
        };
        let mut new = new;
        // Keep the comment on the old line.
        if let (Some(old), Some(v)) = (
            table.get(e.key).and_then(Item::as_value),
            new.as_value_mut(),
        ) {
            *v.decor_mut() = old.decor().clone();
        }
        drop(table.insert(e.key, new));
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(io_err)?;
    }
    let tmp = path.with_extension("toml.tmp");
    fs::write(&tmp, doc.to_string()).map_err(io_err)?;
    fs::rename(&tmp, path).map_err(io_err)
}
