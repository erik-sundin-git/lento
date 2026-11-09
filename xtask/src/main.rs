// SPDX-License-Identifier: GPL-3.0-or-later
//! Project automation. Run `cargo xtask <task>`.
//!
//! Tasks:
//! - `check`: everything CI runs (fmt, clippy, tests, licence and naming checks).
//! - `names`: only the forbidden-name check.
//! - `fixtures`: encode the format fixture set into `target/fixtures/` (needs ffmpeg).

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

fn main() -> ExitCode {
    let task = std::env::args().nth(1).unwrap_or_default();
    let result = match task.as_str() {
        "check" => check(),
        "names" => names(),
        "fixtures" => fixtures(),
        _ => {
            eprintln!("usage: cargo xtask <check|names|fixtures>");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("xtask: {e}");
            ExitCode::FAILURE
        }
    }
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask lives in a subdirectory of the workspace")
        .to_path_buf()
}

fn run(args: &[&str]) -> Result<(), String> {
    eprintln!("$ {}", args.join(" "));
    let status = Command::new(args[0])
        .args(&args[1..])
        .current_dir(root())
        .status()
        .map_err(|e| format!("failed to start {}: {e}", args[0]))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("`{}` failed ({status})", args.join(" ")))
    }
}

fn check() -> Result<(), String> {
    run(&["cargo", "fmt", "--all", "--check"])?;
    run(&[
        "cargo",
        "clippy",
        "--workspace",
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ])?;
    run(&["cargo", "test", "--workspace"])?;
    // cargo-deny --offline needs every target's crates in the local cache.
    run(&["cargo", "fetch", "--quiet"])?;
    run(&[
        "cargo",
        "deny",
        "--offline",
        "check",
        "licenses",
        "bans",
        "sources",
    ])?;
    names()?;
    eprintln!("xtask check: all green");
    Ok(())
}

/// Generate every format fixture (see `slowdown_testkit::fixtures`).
fn fixtures() -> Result<(), String> {
    use slowdown_testkit::fixtures;
    let dir = fixtures::fixtures_dir();
    eprintln!("fixtures: generating into {}", dir.display());
    let paths = fixtures::generate_all(&dir).map_err(|e| format!("fixtures: {e}"))?;
    for p in &paths {
        eprintln!("  {}", p.display());
    }
    eprintln!("fixtures: {} files ready", paths.len());
    Ok(())
}

/// Places where the original product's names may legitimately appear.
const NAME_ALLOWED: &[&str] = &[
    "docs/legal",
    "docs/research",
    "PLAN.md",
    "CLAUDE.md",
    "xtask/src/main.rs",
    "target",
    ".git",
    ".claude",
];

/// Trademarks of the original product. Matched case-insensitively.
const FORBIDDEN: &[&str] = &[
    "amazing slow downer",
    "amazingslowdowner",
    "ronimusic",
    "roni music",
];

fn names() -> Result<(), String> {
    let root = root();
    let mut hits = Vec::new();
    walk(&root, &root, &mut hits);
    if hits.is_empty() {
        eprintln!("names: ok");
        Ok(())
    } else {
        for h in &hits {
            eprintln!("  {h}");
        }
        Err(format!(
            "{} forbidden-name hit(s); see CLAUDE.md rule 2",
            hits.len()
        ))
    }
}

fn walk(root: &Path, dir: &Path, hits: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        if NAME_ALLOWED
            .iter()
            .any(|a| rel == *a || rel.starts_with(&format!("{a}/")))
        {
            continue;
        }
        if path.is_dir() {
            // Build output anywhere in the tree (e.g. spikes/*/target) is never checked.
            if entry.file_name() == "target" {
                continue;
            }
            walk(root, &path, hits);
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        for (n, line) in text.lines().enumerate() {
            let lower = line.to_lowercase();
            let bad_word = FORBIDDEN.iter().any(|f| lower.contains(f));
            // "ASD" as a standalone word, or "asd"/"clone" inside a package name.
            let bad_abbrev = line
                .split(|c: char| !c.is_ascii_alphanumeric())
                .any(|w| w == "ASD");
            let bad_pkg = lower.trim_start().starts_with("name =")
                && (lower.contains("asd") || lower.contains("clone"));
            if bad_word || bad_abbrev || bad_pkg {
                hits.push(format!("{rel}:{}: {}", n + 1, line.trim()));
            }
        }
    }
}
