// SPDX-License-Identifier: GPL-3.0-or-later
//! SPEC-CLI-030 AC1: XDG paths and `load()` end to end, with a temporary HOME.
//!
//! This binary holds a single test because it changes the process environment.
#![allow(clippy::unwrap_used)] // Tests panic on purpose when loading fails.

use slowdown_config::{Overrides, Paths, Source, load};
use slowdown_types::Quality;
use std::{fs, path::PathBuf};

#[test]
fn spec_cli_030_ac1_xdg_paths_with_temporary_home() {
    let home = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("xdg-home");
    let _ = fs::remove_dir_all(&home);
    let xdg = home.join("xdg-config");
    // SAFETY: this is the only test in this binary, so no other thread reads
    // or writes the environment while it runs. `vars_os` cannot panic on
    // non-UTF-8 variables.
    unsafe {
        let ours =
            std::env::vars_os().filter(|(k, _)| k.to_string_lossy().starts_with("SLOWDOWN_"));
        for (k, _) in ours {
            std::env::remove_var(k);
        }
        std::env::set_var("HOME", &home);
        std::env::remove_var("XDG_CONFIG_HOME");
        std::env::remove_var("XDG_DATA_HOME");
    }
    #[cfg(target_os = "linux")]
    {
        let paths = Paths::system().unwrap();
        assert_eq!(paths.config_file, home.join(".config/slowdown/config.toml"));
        let sessions = home.join(".local/share/slowdown/sessions");
        assert_eq!(paths.session_dir, sessions);

        // SAFETY: as above.
        unsafe { std::env::set_var("XDG_CONFIG_HOME", &xdg) };
        let paths = Paths::system().unwrap();
        assert_eq!(paths.config_file, xdg.join("slowdown/config.toml"));
    }
    #[cfg(not(target_os = "linux"))]
    let _ = &xdg;

    let paths = Paths::system().unwrap();
    fs::create_dir_all(paths.config_file.parent().unwrap()).unwrap();
    fs::write(&paths.config_file, "[defaults]\nquality = \"balanced\"\n").unwrap();
    let loaded = load(&Overrides::default()).unwrap();
    let quality = loaded.config.resolve(None).quality;
    assert_eq!(
        (quality.value, quality.source),
        (Quality::Balanced, Source::File)
    );
    assert_eq!(loaded.config.source, Some(paths.config_file));
    assert_eq!(loaded.config.session_dir, paths.session_dir);
}
