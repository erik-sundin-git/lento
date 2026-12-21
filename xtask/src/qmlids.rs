// SPDX-License-Identifier: GPL-3.0-or-later
//! Every literal id used as `Tr.t("…")` in the Qt GUI's QML must exist in the English and the
//! Swedish Fluent files (ADR 0010, ADR 0012). Grep-based, like the Rust id test in
//! `crates/control/tests/control/i18n.rs`.

use std::collections::BTreeSet;
use std::path::Path;

/// The message ids defined at the top level of a `.ftl` file (`id = ...` at column 0).
pub fn ftl_ids(ftl: &str) -> BTreeSet<String> {
    ftl.lines()
        .filter_map(|l| {
            let (id, _) = l.split_once('=')?;
            let id = id.trim_end();
            let ok = id.chars().next().is_some_and(|c| c.is_ascii_lowercase())
                && id
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
            ok.then(|| id.to_owned())
        })
        .collect()
}

/// The literal ids of `Tr.t("id"` / `Tr.t('id'` calls in `qml` (a non-literal first argument is skipped).
pub fn qml_ids(qml: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (at, pat) in qml.match_indices("Tr.t(") {
        let before = qml[..at].chars().next_back();
        if before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '.') {
            continue;
        }
        let rest = qml[at + pat.len()..].trim_start();
        let Some(quote) = rest.chars().next().filter(|c| *c == '"' || *c == '\'') else {
            continue;
        };
        let rest = &rest[1..];
        if let Some(end) = rest.find(quote) {
            out.push(rest[..end].to_owned());
        }
    }
    out
}

/// One line per id of `qml` missing from `en` or `sv`.
pub fn missing(file: &str, qml: &str, en: &BTreeSet<String>, sv: &BTreeSet<String>) -> Vec<String> {
    let mut out = Vec::new();
    for id in qml_ids(qml) {
        for (name, ids) in [("en", en), ("sv", sv)] {
            if !ids.contains(&id) {
                out.push(format!("{file}: Tr.t(\"{id}\") is not in the {name} .ftl"));
            }
        }
    }
    out
}

/// Checks every `.qml` file under `qml_dir` against the `.ftl` files under `i18n_dir`.
pub fn check(i18n_dir: &Path, files: &[std::path::PathBuf]) -> Result<(), String> {
    let read = |l: &str| {
        std::fs::read_to_string(i18n_dir.join(l).join("lento.ftl"))
            .map(|t| ftl_ids(&t))
            .map_err(|e| format!("qml ids: {l} .ftl: {e}"))
    };
    let (en, sv) = (read("en")?, read("sv")?);
    let mut problems = Vec::new();
    for f in files {
        let text = std::fs::read_to_string(f).map_err(|e| format!("{}: {e}", f.display()))?;
        problems.extend(missing(&f.display().to_string(), &text, &en, &sv));
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_missing_ids_in_either_language() {
        let en = ftl_ids("a-one = 1\nb-two = 2\n# c-three = x\n  indented = no\n");
        let sv = ftl_ids("a-one = 1\n");
        let qml = "title: Tr.t(\"a-one\") + Tr.t( \"b-two\", {x: 1}) + Tr.t(dyn) + xTr.t(\"zz\")";
        let m = missing("Main.qml", qml, &en, &sv);
        assert_eq!(m.len(), 1, "{m:?}");
        assert!(m[0].contains("b-two") && m[0].contains("sv"));
        assert!(!ftl_ids("c-three = x").is_empty());
    }

    #[test]
    fn single_quoted_ids_are_checked_too() {
        assert_eq!(qml_ids("Tr.t('a-one') + Tr.t(\"b\")"), ["a-one", "b"]);
    }
}
