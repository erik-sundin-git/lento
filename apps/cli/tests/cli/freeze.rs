// SPDX-License-Identifier: GPL-3.0-or-later
//! CLI freeze for 1.0 (M6-08): every subcommand path, flag, alias and positional of the clap
//! tree is listed in `snapshots/cli-flags-v1.txt`. Removing or renaming one fails the test;
//! so does an addition (the file must stay current). `LENTO_UPDATE_FLAGS=1` rewrites the file.

#![allow(dead_code, clippy::unwrap_used)]
use clap::CommandFactory;
use std::fmt::Write as _;

#[path = "../../src/args.rs"]
mod args;

const FILE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/cli/snapshots/cli-flags-v1.txt"
);

fn walk(cmd: &clap::Command, path: &str, lines: &mut Vec<String>) {
    let hidden = |h: bool| if h { " [hidden]" } else { "" };
    lines.push(format!("cmd {path}{}", hidden(cmd.is_hide_set())));
    for a in cmd.get_all_aliases() {
        lines.push(format!("cmd {path} alias {a}"));
    }
    for arg in cmd.get_arguments() {
        let id = arg.get_id().as_str();
        if matches!(id, "help" | "version") {
            continue;
        }
        let mut s = format!("arg {path} ");
        if arg.is_positional() {
            let _ = write!(s, "<{id}>");
        } else {
            let mut names = vec![];
            if let Some(l) = arg.get_long() {
                names.push(format!("--{l}"));
            }
            if let Some(c) = arg.get_short() {
                names.push(format!("-{c}"));
            }
            for l in arg.get_all_aliases().into_iter().flatten() {
                names.push(format!("--{l}"));
            }
            for c in arg.get_all_short_aliases().into_iter().flatten() {
                names.push(format!("-{c}"));
            }
            names.sort();
            s.push_str(&names.join(" "));
        }
        s.push_str(hidden(arg.is_hide_set()));
        lines.push(s);
    }
    for sub in cmd.get_subcommands() {
        if sub.get_name() == "help" {
            continue;
        }
        walk(sub, &format!("{path} {}", sub.get_name()), lines);
    }
}

fn inventory() -> String {
    let cmd = args::Cli::command();
    let mut lines = vec![];
    walk(&cmd, cmd.get_name(), &mut lines);
    lines.sort();
    lines.dedup();
    lines.join("\n") + "\n"
}

#[test]
fn cli_flags_match_frozen_v1_inventory() {
    let now = inventory();
    if std::env::var_os("LENTO_UPDATE_FLAGS").is_some() {
        std::fs::write(FILE, &now).unwrap();
        return;
    }
    let frozen = std::fs::read_to_string(FILE).unwrap_or_default();
    let old: std::collections::BTreeSet<&str> = frozen.lines().collect();
    let new: std::collections::BTreeSet<&str> = now.lines().collect();
    let removed: Vec<_> = old.difference(&new).collect();
    let added: Vec<_> = new.difference(&old).collect();
    assert!(
        removed.is_empty(),
        "CLI flags/subcommands removed or renamed after the 1.0 freeze: {removed:#?}"
    );
    assert!(
        added.is_empty(),
        "CLI additions not in {FILE}; append these lines (or run with LENTO_UPDATE_FLAGS=1):\n{}",
        added
            .iter()
            .map(|l| l.to_string())
            .collect::<Vec<_>>()
            .join("\n")
    );
}
