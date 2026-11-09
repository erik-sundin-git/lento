// SPDX-License-Identifier: GPL-3.0-or-later
//! SPEC-CLI-030: environment and flag layering, without touching the process
//! environment (the environment is passed in as a lookup).
#![allow(clippy::unwrap_used)] // Tests panic on purpose when loading fails.

use slowdown_config::{Config, Overrides, Paths, load_with};
use slowdown_types::{Pitch, Quality, Speed};
use std::{collections::HashMap, path::PathBuf};

fn paths() -> Paths {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("config-layering");
    Paths {
        config_file: dir.join("config/config.toml"),
        session_dir: dir.join("data/sessions"),
    }
}

fn load(env: &[(&str, &str)], flags: &Overrides) -> Config {
    let env: HashMap<String, String> = env
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    load_with(flags, &paths(), |k| env.get(k).cloned())
        .unwrap()
        .config
}

/// SPEC-CLI-030 AC3 / README precedence: flag > env > default.
#[test]
fn spec_cli_030_ac3_precedence_table() {
    let flag = Overrides {
        device: Some("flag-dev".into()),
        ..Overrides::default()
    };
    let none = Overrides::default();
    let env: &[(&str, &str)] = &[("SLOWDOWN_DEVICE", "env-dev")];
    type Env<'a> = &'a [(&'a str, &'a str)];
    let rows: [(Env, &Overrides, Option<&str>); 4] = [
        (&[], &none, None),
        (env, &none, Some("env-dev")),
        (env, &flag, Some("flag-dev")),
        (&[], &flag, Some("flag-dev")),
    ];
    for (i, (env, flags, want)) in rows.into_iter().enumerate() {
        assert_eq!(load(env, flags).audio.device.as_deref(), want, "row {i}");
    }
}

/// Built-in defaults, and the processing flags override them.
#[test]
fn defaults_and_processing_flags() {
    let cfg = load(&[], &Overrides::default());
    assert_eq!(cfg.defaults.speed, Speed::NORMAL);
    assert_eq!(cfg.defaults.pitch, Pitch::ZERO);
    assert_eq!(cfg.defaults.quality, Quality::Finer);
    assert_eq!(cfg.session_dir, paths().session_dir);
    assert_eq!((cfg.source, cfg.log), (None, None));

    let flags = Overrides {
        speed: Some(Speed::from_percent(70.0).value),
        pitch: Some(Pitch::from_cents(-200).value),
        quality: Some(Quality::Short),
        ..Overrides::default()
    };
    let cfg = load(&[], &flags);
    assert_eq!(cfg.defaults.speed.percent(), 70.0);
    assert_eq!(cfg.defaults.pitch.total_cents(), -200);
    assert_eq!(cfg.defaults.quality, Quality::Short);
}

/// SPEC-CLI-030 AC2: SLOWDOWN_SESSION_DIR and SLOWDOWN_LOG; empty means unset.
#[test]
fn spec_cli_030_ac2_environment() {
    let env = [
        ("SLOWDOWN_SESSION_DIR", "/srv/sessions"),
        ("SLOWDOWN_LOG", "debug"),
    ];
    let cfg = load(&env, &Overrides::default());
    assert_eq!(cfg.session_dir, PathBuf::from("/srv/sessions"));
    assert_eq!(cfg.log.as_deref(), Some("debug"));

    let cfg = load(
        &[("SLOWDOWN_DEVICE", ""), ("SLOWDOWN_SESSION_DIR", "")],
        &Overrides::default(),
    );
    assert_eq!(cfg.audio.device, None);
    assert_eq!(cfg.session_dir, paths().session_dir);
}
