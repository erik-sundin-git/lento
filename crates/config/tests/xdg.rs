// SPDX-License-Identifier: GPL-3.0-or-later
//! SPEC-CLI-030 AC1: XDG paths and `load()` end to end, with a temporary HOME.
//!
//! This binary holds a single test because it changes the process environment.
#![allow(clippy::unwrap_used)] // Tests panic on purpose when loading fails.

use slowdown_config::{Overrides, Paths, load};
use slowdown_types::Quality;
use std::{fs, path::PathBuf};

#[test]
fn spec_cli_030_ac1_xdg_paths_with_temporary_home() {
    let home = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("xdg-home");
    let _ = fs::remove_dir_all(&home);
    let xdg = home.join("xdg-config");
    // SAFETY: this is the only test in this binary, so no other thread reads
    // or writes the environment while it runs.
    unsafe {
        for (k, _) in std::env::vars().filter(|(k, _)| k.starts_with("SLOWDOWN_")) {
            std::env::remove_var(k);
        }
        std::env::set_var("HOME", &home);
        std::env::remove_var("XDG_CONFIG_HOME");
        std::env::remove_var("XDG_DATA_HOME");
    }
    let paths = Paths::system().unwrap();
    assert_eq!(paths.config_file, home.join(".config/slowdown/config.toml"));
    assert_eq!(
        paths.session_dir,
        home.join(".local/share/slowdown/sessions")
    );

    // SAFETY: as above.
    unsafe { std::env::set_var("XDG_CONFIG_HOME", &xdg) };
    let paths = Paths::system().unwrap();
    assert_eq!(paths.config_file, xdg.join("slowdown/config.toml"));

    fs::create_dir_all(xdg.join("slowdown")).unwrap();
    fs::write(&paths.config_file, "[defaults]\nquality = \"balanced\"\n").unwrap();
    let loaded = load(&Overrides::default()).unwrap();
    assert_eq!(loaded.config.defaults.quality, Quality::R2Mixed);
    assert_eq!(loaded.config.source, Some(paths.config_file));
}
