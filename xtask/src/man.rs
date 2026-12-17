// SPDX-License-Identifier: GPL-3.0-or-later
//! `cargo xtask man [out-dir]`: man pages from the CLI's clap definitions (`lento.1`, then one
//! `lento-<sub>[-<sub>].1` per subcommand, recursively). `clap_mangen` lives in xtask only.

use std::path::{Path, PathBuf};

use clap::CommandFactory;

#[allow(dead_code)]
#[path = "../../apps/cli/src/args.rs"]
mod cli_args;

/// Writes every page into `out`; returns the file paths.
pub fn generate(out: &Path) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(out).map_err(|e| e.to_string())?;
    let mut written = Vec::new();
    let mut cmd = cli_args::Cli::command();
    cmd.build();
    page(&cmd, "lento", out, &mut written)?;
    Ok(written)
}

fn page(
    cmd: &clap::Command,
    name: &str,
    out: &Path,
    written: &mut Vec<PathBuf>,
) -> Result<(), String> {
    let mut buf = Vec::new();
    clap_mangen::Man::new(
        cmd.clone()
            .name(&*Box::leak(name.to_string().into_boxed_str())),
    )
    .render(&mut buf)
    .map_err(|e| e.to_string())?;
    let path = out.join(format!("{name}.1"));
    std::fs::write(&path, buf).map_err(|e| e.to_string())?;
    written.push(path);
    for sub in cmd.get_subcommands().filter(|s| !s.is_hide_set()) {
        page(sub, &format!("{name}-{}", sub.get_name()), out, written)?;
    }
    Ok(())
}

/// The task entry point: `out-dir` defaults to `target/man`.
pub fn run(out: Option<String>) -> Result<(), String> {
    let dir = out.map_or_else(|| crate::root().join("target/man"), PathBuf::from);
    let files = generate(&dir)?;
    println!("man: {} pages in {}", files.len(), dir.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    #[test]
    fn pages_for_root_and_every_subcommand() {
        let dir = std::env::temp_dir().join(format!("lento-man-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        super::generate(&dir).unwrap();
        let cmd = super::cli_args::Cli::command();
        let mut names = vec!["lento".to_string()];
        for s in cmd.get_subcommands().filter(|s| !s.is_hide_set()) {
            names.push(format!("lento-{}", s.get_name()));
        }
        assert!(names.len() > 2);
        for n in &names {
            let text = std::fs::read_to_string(dir.join(format!("{n}.1"))).unwrap();
            assert!(text.lines().any(|l| l.starts_with(".TH ")), "{n}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
