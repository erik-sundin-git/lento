// SPDX-License-Identifier: GPL-3.0-or-later
//! Translation files stay in step (ADR 0010): same ids, same placeholders, and every id used
//! in the source exists.
#![allow(clippy::unwrap_used)] // Tests panic on purpose.

use lento_control::i18n::{EN_FTL, SV_FTL};
use std::collections::BTreeMap;
use std::path::Path;

/// id -> sorted placeholder names, for the top-level messages of a `.ftl` file.
fn messages(src: &str) -> BTreeMap<String, Vec<String>> {
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut current: Option<String> = None;
    for line in src.lines() {
        let mut body = line;
        if line.chars().next().is_some_and(|c| c.is_ascii_alphabetic()) {
            if let Some((id, rest)) = line.split_once('=') {
                let id = id.trim().to_owned();
                out.insert(id.clone(), Vec::new());
                current = Some(id);
                body = rest;
            }
        } else if !line.starts_with(' ') {
            current = None;
        }
        if let Some(id) = &current {
            let v = out.get_mut(id).unwrap();
            for part in body.split('$').skip(1) {
                let name: String = part
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                    .collect();
                v.push(name);
            }
        }
    }
    for v in out.values_mut() {
        v.sort();
        v.dedup();
    }
    out
}

#[test]
fn every_english_id_exists_in_swedish_and_the_reverse() {
    let (en, sv) = (messages(EN_FTL), messages(SV_FTL));
    assert!(!en.is_empty());
    for id in en.keys() {
        assert!(sv.contains_key(id), "{id} missing in sv");
    }
    for id in sv.keys() {
        assert!(en.contains_key(id), "{id} is stale in sv");
    }
}

#[test]
fn placeholders_match_per_message() {
    let (en, sv) = (messages(EN_FTL), messages(SV_FTL));
    for (id, args) in &en {
        if let Some(other) = sv.get(id) {
            assert_eq!(args, other, "placeholders of {id}");
        }
    }
}

fn rust_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if p.file_name().is_some_and(|n| n != "target") {
                rust_files(&p, out);
            }
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

#[test]
fn ids_used_in_the_source_exist_in_english() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    rust_files(&root.join("crates/control/src"), &mut files);
    rust_files(&root.join("apps"), &mut files);
    let en = messages(EN_FTL);
    let mut seen = 0;
    for f in files {
        if f.ends_with("control/src/i18n.rs")
            || f.ends_with("gui/src/i18n.rs")
            || f.ends_with("cli/src/i18n.rs")
        {
            continue; // its unit tests use made-up ids on purpose
        }
        let text = std::fs::read_to_string(&f).unwrap();
        for pat in ["tr(", "tr_args(", "title_id: ", "tr!(", "name_id: "] {
            for (at, _) in text.match_indices(pat) {
                let before = text[..at].chars().next_back();
                if before.is_some_and(|c| c.is_alphanumeric() || c == '_') {
                    continue; // `str("`, `ctr("`, `title_id: `: not a translation call
                }
                // rustfmt may put the id on the next line; a non-literal argument is skipped.
                let rest = text[at + pat.len()..].trim_start();
                let Some(rest) = rest.strip_prefix('"') else {
                    continue;
                };
                let id = &rest[..rest.find('"').unwrap()];
                seen += 1;
                assert!(en.contains_key(id), "{}: unknown id {id}", f.display());
            }
        }
    }
    // Menu items name their id as a plain literal next to the label.
    let menu = std::fs::read_to_string(root.join("crates/control/src/menu.rs")).unwrap();
    for (at, _) in menu.match_indices("\"menu-item-") {
        let rest = &menu[at + 1..];
        let id = &rest[..rest.find('"').unwrap()];
        seen += 1;
        assert!(en.contains_key(id), "menu.rs: unknown id {id}");
    }
    // The key tables name ids as plain literals (what each row does, and its group).
    for (file, prefix) in [("gui_keys.rs", "\"keys-"), ("actions.rs", "\"tui-")] {
        let src = std::fs::read_to_string(root.join("crates/control/src").join(file)).unwrap();
        for (at, _) in src.match_indices(prefix) {
            let rest = &src[at + 1..];
            let id = &rest[..rest.find('"').unwrap()];
            seen += 1;
            assert!(en.contains_key(id), "{file}: unknown id {id}");
        }
    }
    assert!(seen >= 5, "found only {seen} ids; is the scan broken?");
}
