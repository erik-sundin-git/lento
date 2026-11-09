// SPDX-License-Identifier: GPL-3.0-or-later
//! SPEC-CLI-030: config file, environment and flag layering, without touching
//! the process environment (the environment is passed in as a lookup).
#![allow(clippy::unwrap_used)] // Tests panic on purpose when loading fails.

use slowdown_config::{Config, ConfigError, Overrides, Paths, Warning, load_with};
use slowdown_types::{Pitch, Quality, Speed};
use std::{collections::HashMap, fs, path::PathBuf};

/// A fresh temporary HOME-like directory with the default paths inside it.
fn home(name: &str) -> (PathBuf, Paths) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("config-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("config")).unwrap();
    let paths = Paths {
        config_file: dir.join("config/config.toml"),
        session_dir: dir.join("data/sessions"),
    };
    (dir, paths)
}

fn load(
    paths: &Paths,
    env: &[(&str, &str)],
    flags: &Overrides,
) -> Result<(Config, Vec<Warning>), ConfigError> {
    let env: HashMap<String, String> = env
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    let loaded = load_with(flags, paths, |k| env.get(k).cloned())?;
    Ok((loaded.config, loaded.warnings))
}

/// SPEC-CLI-030 AC3 / README precedence: flag > env > file > default.
#[test]
fn spec_cli_030_ac3_precedence_table() {
    let flag = Overrides {
        device: Some("flag-dev".into()),
        ..Overrides::default()
    };
    let none = Overrides::default();
    // (file has device, env has device, flags) -> expected device
    let rows: [(bool, bool, &Overrides, Option<&str>); 6] = [
        (false, false, &none, None),
        (true, false, &none, Some("file-dev")),
        (true, true, &none, Some("env-dev")),
        (false, true, &none, Some("env-dev")),
        (true, true, &flag, Some("flag-dev")),
        (false, false, &flag, Some("flag-dev")),
    ];
    for (i, (file, env, flags, want)) in rows.into_iter().enumerate() {
        let (_dir, paths) = home(&format!("prec-{i}"));
        if file {
            fs::write(&paths.config_file, "[audio]\ndevice = \"file-dev\"\n").unwrap();
        }
        let env: &[(&str, &str)] = if env {
            &[("SLOWDOWN_DEVICE", "env-dev")]
        } else {
            &[]
        };
        let (cfg, warnings) = load(&paths, env, flags).unwrap();
        assert_eq!(cfg.audio.device.as_deref(), want, "row {i}");
        assert!(warnings.is_empty(), "row {i}: {warnings:?}");
    }
}

/// SPEC-CLI-030 AC1: the sections and the processing defaults they hold.
#[test]
fn spec_cli_030_ac1_sections() {
    let (_dir, paths) = home("sections");
    let file = r#"
        [defaults]
        speed = "70%"
        pitch = -2
        quality = "fast"
        [render]
        bits = "24"
        dither = "none"
        [keys]
        toggle = "Space"
        [eq.presets.bright]
        "8k" = 3.0
    "#;
    fs::write(&paths.config_file, file).unwrap();
    let (cfg, warnings) = load(&paths, &[], &Overrides::default()).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    assert_eq!(cfg.defaults.speed.percent(), 70.0);
    assert_eq!(cfg.defaults.pitch.total_cents(), -200);
    assert_eq!(cfg.defaults.quality, Quality::Short);
    assert_eq!(cfg.render.bits.as_deref(), Some("24"));
    assert_eq!(cfg.render.dither.as_deref(), Some("none"));
    assert_eq!(cfg.keys["toggle"], "Space");
    assert!(cfg.eq_presets.contains_key("bright"));
    assert_eq!(cfg.source.as_deref(), Some(paths.config_file.as_path()));

    let flags = Overrides {
        speed: Some(Speed::NORMAL),
        pitch: Some(Pitch::ZERO),
        quality: Some(Quality::Finer),
        ..Overrides::default()
    };
    let (cfg, _) = load(&paths, &[], &flags).unwrap();
    assert_eq!(cfg.defaults.speed, Speed::NORMAL);
    assert_eq!(cfg.defaults.pitch, Pitch::ZERO);
    assert_eq!(cfg.defaults.quality, Quality::Finer);
}

/// Built-in defaults when there is no config file at all.
#[test]
fn defaults_without_file() {
    let (_dir, paths) = home("nofile");
    let (cfg, warnings) = load(&paths, &[], &Overrides::default()).unwrap();
    assert!(warnings.is_empty());
    assert_eq!(cfg.defaults.speed, Speed::NORMAL);
    assert_eq!(cfg.defaults.quality, Quality::Finer);
    assert_eq!(cfg.session_dir, paths.session_dir);
    assert_eq!(cfg.source, None);
    assert_eq!(cfg.log, None);
}

/// SPEC-CLI-030 AC3: an unknown key is a warning, not an error.
#[test]
fn spec_cli_030_ac3_unknown_keys_warn() {
    let (_dir, paths) = home("unknown");
    let file = "colour = 1\n[audio]\ndevise = \"x\"\n[eq]\nbands = 10\n[ui]\ntheme = \"dark\"\n";
    fs::write(&paths.config_file, file).unwrap();
    let (_, warnings) = load(&paths, &[], &Overrides::default()).unwrap();
    let mut keys: Vec<String> = warnings.iter().map(ToString::to_string).collect();
    keys.sort();
    assert_eq!(keys.len(), 4, "{keys:?}");
    for (w, key) in keys
        .iter()
        .zip(["audio.devise", "colour", "eq.bands", "ui"])
    {
        assert!(w.contains(&format!("`{key}`")), "{w}");
    }
}

/// SPEC-CLI-030 AC2: SLOWDOWN_CONFIG, SLOWDOWN_SESSION_DIR, SLOWDOWN_LOG; `--config` wins.
#[test]
fn spec_cli_030_ac2_environment() {
    let (dir, paths) = home("env");
    let env_file = dir.join("env.toml");
    let flag_file = dir.join("flag.toml");
    fs::write(&paths.config_file, "[defaults]\nquality = \"fast\"\n").unwrap();
    fs::write(&env_file, "[defaults]\nquality = \"balanced\"\n").unwrap();
    fs::write(&flag_file, "[defaults]\nquality = \"best\"\n").unwrap();
    let env_file_s = env_file.to_str().unwrap();
    let env = [
        ("SLOWDOWN_CONFIG", env_file_s),
        ("SLOWDOWN_SESSION_DIR", "/srv/sessions"),
        ("SLOWDOWN_LOG", "debug"),
    ];
    let (cfg, _) = load(&paths, &env, &Overrides::default()).unwrap();
    assert_eq!(cfg.defaults.quality, Quality::R2Mixed);
    assert_eq!(cfg.session_dir, PathBuf::from("/srv/sessions"));
    assert_eq!(cfg.log.as_deref(), Some("debug"));

    let flags = Overrides {
        config: Some(flag_file),
        ..Overrides::default()
    };
    let (cfg, _) = load(&paths, &env, &flags).unwrap();
    assert_eq!(cfg.defaults.quality, Quality::Finer);

    // An empty variable counts as unset.
    let (cfg, _) = load(&paths, &[("SLOWDOWN_CONFIG", "")], &Overrides::default()).unwrap();
    assert_eq!(cfg.defaults.quality, Quality::Short);
}

/// A config file named explicitly must exist; bad values are errors with the key.
#[test]
fn explicit_missing_file_and_bad_values() {
    let (dir, paths) = home("errors");
    let missing = dir.join("nope.toml");
    let env = [("SLOWDOWN_CONFIG", missing.to_str().unwrap())];
    let err = load(&paths, &env, &Overrides::default()).unwrap_err();
    assert!(matches!(err, ConfigError::Io { .. }), "{err}");

    for (file, key) in [
        ("[defaults]\nquality = \"ultra\"\n", "defaults.quality"),
        ("[defaults]\nspeed = true\n", "defaults.speed"),
        ("audio = 3\n", "audio"),
        ("[keys]\nplay = 1\n", "keys.play"),
    ] {
        fs::write(&paths.config_file, file).unwrap();
        let err = load(&paths, &[], &Overrides::default()).unwrap_err();
        assert!(err.to_string().contains(&format!("`{key}`")), "{err}");
    }
    fs::write(&paths.config_file, "[defaults\n").unwrap();
    let err = load(&paths, &[], &Overrides::default()).unwrap_err();
    assert!(matches!(err, ConfigError::Toml { .. }), "{err}");
}

/// SPEC-CLI-003 AC2: an out-of-range value in the file is clamped with a warning.
#[test]
fn out_of_range_file_value_clamped() {
    let (_dir, paths) = home("clamp");
    fs::write(&paths.config_file, "[defaults]\nspeed = 3.5\n").unwrap();
    let (cfg, warnings) = load(&paths, &[], &Overrides::default()).unwrap();
    assert_eq!(cfg.defaults.speed, Speed::MAX);
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].to_string().contains("defaults.speed"));
}
