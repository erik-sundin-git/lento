// SPDX-License-Identifier: GPL-3.0-or-later
//! SPEC-CLI-030: config file, session, environment and flag layering, without
//! touching the process environment (the environment is passed in as a lookup).
#![allow(clippy::unwrap_used)] // Tests panic on purpose when loading fails.

use slowdown_config::{Config, ConfigError, Layer, Overrides, Paths, Source, Warning, load_with};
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
    paths: Option<&Paths>,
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

fn pct(p: f64) -> Speed {
    Speed::from_percent(p).value
}

fn flags(layer: Layer) -> Overrides {
    Overrides {
        config: None,
        flags: layer,
    }
}

/// SPEC-CLI-030 AC3 / README precedence for the device: flag > env > file > default.
#[test]
fn spec_cli_030_ac3_precedence_table() {
    let flag = flags(Layer {
        device: Some("flag-dev".into()),
        ..Layer::default()
    });
    let none = Overrides::default();
    // (file has device, env has device, flags) -> expected device and source
    let rows: [(bool, bool, &Overrides, Option<&str>, Source); 6] = [
        (false, false, &none, None, Source::Default),
        (true, false, &none, Some("file-dev"), Source::File),
        (true, true, &none, Some("env-dev"), Source::Env),
        (false, true, &none, Some("env-dev"), Source::Env),
        (true, true, &flag, Some("flag-dev"), Source::Flag),
        (false, false, &flag, Some("flag-dev"), Source::Flag),
    ];
    for (i, (file, env, flags, want, source)) in rows.into_iter().enumerate() {
        let (_dir, paths) = home(&format!("prec-{i}"));
        if file {
            fs::write(&paths.config_file, "[audio]\ndevice = \"file-dev\"\n").unwrap();
        }
        let env: &[(&str, &str)] = if env {
            &[("SLOWDOWN_DEVICE", "env-dev")]
        } else {
            &[]
        };
        let (cfg, warnings) = load(Some(&paths), env, flags).unwrap();
        let device = cfg.resolve(None).device;
        assert_eq!(device.value.as_deref(), want, "row {i}");
        assert_eq!(device.source, source, "row {i}");
        assert!(warnings.is_empty(), "row {i}: {warnings:?}");
    }
}

/// Review 1, README precedence: the session sits between the file and env/flags.
#[test]
fn session_layer_between_file_and_flags() {
    let (_dir, paths) = home("session");
    fs::write(&paths.config_file, "[defaults]\nspeed = \"70%\"\n").unwrap();
    let session = Layer {
        speed: Some(pct(50.0)),
        ..Layer::default()
    };
    let (cfg, _) = load(Some(&paths), &[], &Overrides::default()).unwrap();
    assert_eq!(cfg.resolve(None).speed.value, pct(70.0));
    assert_eq!(cfg.resolve(None).speed.source, Source::File);
    let s = cfg.resolve(Some(&session)).speed;
    assert_eq!((s.value, s.source), (pct(50.0), Source::Session));

    let flag = flags(Layer {
        speed: Some(pct(80.0)),
        ..Layer::default()
    });
    let (cfg, _) = load(Some(&paths), &[], &flag).unwrap();
    let s = cfg.resolve(Some(&session)).speed;
    assert_eq!((s.value, s.source), (pct(80.0), Source::Flag));
    // The file value is kept as its own layer, not overwritten by the flag.
    assert_eq!(cfg.file.speed, Some(pct(70.0)));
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
    let (cfg, warnings) = load(Some(&paths), &[], &Overrides::default()).unwrap();
    assert!(warnings.is_empty(), "{warnings:?}");
    let s = cfg.resolve(None);
    assert_eq!(s.speed.value.percent(), 70.0);
    assert_eq!(s.pitch.value.total_cents(), -200);
    assert_eq!(s.quality.value, Quality::Fast);
    assert_eq!(cfg.render.bits.as_deref(), Some("24"));
    assert_eq!(cfg.render.dither.as_deref(), Some("none"));
    assert_eq!(cfg.keys["toggle"], "Space");
    assert!(cfg.eq_presets.contains_key("bright"));
    assert_eq!(cfg.source.as_deref(), Some(paths.config_file.as_path()));

    let flag = flags(Layer {
        speed: Some(Speed::NORMAL),
        pitch: Some(Pitch::ZERO),
        quality: Some(Quality::Best),
        device: None,
    });
    let (cfg, _) = load(Some(&paths), &[], &flag).unwrap();
    let s = cfg.resolve(None);
    assert_eq!(s.speed.value, Speed::NORMAL);
    assert_eq!(s.pitch.value, Pitch::ZERO);
    assert_eq!(s.quality.value, Quality::Best);
}

/// Built-in defaults when there is no config file at all.
#[test]
fn defaults_without_file() {
    let (_dir, paths) = home("nofile");
    let (cfg, warnings) = load(Some(&paths), &[], &Overrides::default()).unwrap();
    assert!(warnings.is_empty());
    let s = cfg.resolve(None);
    assert_eq!(
        (s.speed.value, s.speed.source),
        (Speed::NORMAL, Source::Default)
    );
    assert_eq!(s.quality.value, Quality::Best);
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
    let (_, warnings) = load(Some(&paths), &[], &Overrides::default()).unwrap();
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
    fs::write(&paths.config_file, "[audio]\ndevice = \"home\"\n").unwrap();
    fs::write(&env_file, "[audio]\ndevice = \"env\"\n").unwrap();
    fs::write(&flag_file, "[audio]\ndevice = \"flag\"\n").unwrap();
    let env_file_s = env_file.to_str().unwrap();
    let env = [
        ("SLOWDOWN_CONFIG", env_file_s),
        ("SLOWDOWN_SESSION_DIR", "/srv/sessions"),
        ("SLOWDOWN_LOG", "debug"),
    ];
    let (cfg, _) = load(Some(&paths), &env, &Overrides::default()).unwrap();
    assert_eq!(cfg.resolve(None).device.value.as_deref(), Some("env"));
    assert_eq!(cfg.session_dir, PathBuf::from("/srv/sessions"));
    assert_eq!(cfg.log.as_deref(), Some("debug"));

    let flags = Overrides {
        config: Some(flag_file),
        flags: Layer::default(),
    };
    let (cfg, _) = load(Some(&paths), &env, &flags).unwrap();
    assert_eq!(cfg.resolve(None).device.value.as_deref(), Some("flag"));

    // An empty variable counts as unset.
    let empty = [("SLOWDOWN_CONFIG", "")];
    let (cfg, _) = load(Some(&paths), &empty, &Overrides::default()).unwrap();
    assert_eq!(cfg.resolve(None).device.value.as_deref(), Some("home"));
}

/// Review 7: no home directory is fine when the config file and session dir are given.
#[test]
fn no_home_needed_when_paths_given() {
    let (dir, _) = home("nohome");
    let file = dir.join("c.toml");
    fs::write(&file, "[defaults]\nquality = \"fast\"\n").unwrap();
    let file_s = file.to_str().unwrap();
    let env = [("SLOWDOWN_CONFIG", file_s), ("SLOWDOWN_SESSION_DIR", "/s")];
    let (cfg, _) = load(None, &env, &Overrides::default()).unwrap();
    assert_eq!(cfg.resolve(None).quality.value, Quality::Fast);
    assert_eq!(cfg.session_dir, PathBuf::from("/s"));

    let err = load(None, &env[..1], &Overrides::default()).unwrap_err();
    assert!(matches!(err, ConfigError::NoHome), "{err}");
    let err = load(None, &env[1..], &Overrides::default()).unwrap_err();
    assert!(matches!(err, ConfigError::NoHome), "{err}");
}

/// A config file named explicitly must exist; invalid TOML is an error.
#[test]
fn explicit_missing_file_and_bad_toml_are_errors() {
    let (dir, paths) = home("errors");
    let missing = dir.join("nope.toml");
    let env = [("SLOWDOWN_CONFIG", missing.to_str().unwrap())];
    let err = load(Some(&paths), &env, &Overrides::default()).unwrap_err();
    assert!(matches!(err, ConfigError::Io { .. }), "{err}");
    fs::write(&paths.config_file, "[defaults\n").unwrap();
    let err = load(Some(&paths), &[], &Overrides::default()).unwrap_err();
    assert!(matches!(err, ConfigError::Toml { .. }), "{err}");
}

/// Review 6: a bad value for a known key warns and falls back to the default.
#[test]
fn bad_known_values_warn_and_use_default() {
    let (_dir, paths) = home("badvalues");
    for (file, key) in [
        ("[defaults]\nquality = \"ultra\"\n", "defaults.quality"),
        ("[defaults]\nspeed = true\n", "defaults.speed"),
        ("[defaults]\npitch = \"3c3\"\n", "defaults.pitch"),
        ("audio = 3\n", "audio"),
        ("[keys]\nplay = 1\n", "keys.play"),
        ("[eq]\npresets = 1\n", "eq.presets"),
    ] {
        fs::write(&paths.config_file, file).unwrap();
        let (cfg, warnings) = load(Some(&paths), &[], &Overrides::default()).unwrap();
        assert_eq!(warnings.len(), 1, "{file}: {warnings:?}");
        assert!(matches!(warnings[0], Warning::Invalid(..)), "{file}");
        assert!(warnings[0].to_string().contains(&format!("`{key}`")));
        let s = cfg.resolve(None);
        assert_eq!(s.quality.value, Quality::Best, "{file}");
        assert_eq!(s.speed.value, Speed::NORMAL, "{file}");
    }
}

/// SPEC-CLI-003 AC2: an out-of-range value in the file is clamped with a warning.
#[test]
fn out_of_range_file_value_clamped() {
    let (_dir, paths) = home("clamp");
    fs::write(&paths.config_file, "[defaults]\nspeed = 3.5\n").unwrap();
    let (cfg, warnings) = load(Some(&paths), &[], &Overrides::default()).unwrap();
    assert_eq!(cfg.resolve(None).speed.value, Speed::MAX);
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].to_string().contains("defaults.speed"));
}

/// SPEC-PLAY-012 AC2: `[gui] playhead_offset_ms` defaults to 0, is read from the file and is
/// clamped to -500..=500 with a warning; a non-number is a warning and leaves the default.
#[test]
fn spec_play_012_ac2_playhead_offset_key() {
    let (_dir, paths) = home("playhead-offset");
    let (cfg, _) = load(Some(&paths), &[], &Overrides::default()).unwrap();
    assert_eq!(cfg.playhead_offset_ms(), 0);
    for (text, want, warned) in [
        ("120", 120, false),
        ("-9000", -500, true),
        ("\"x\"", 0, true),
    ] {
        fs::write(
            &paths.config_file,
            format!("[gui]\nplayhead_offset_ms = {text}\n"),
        )
        .unwrap();
        let (cfg, warnings) = load(Some(&paths), &[], &Overrides::default()).unwrap();
        assert_eq!(cfg.playhead_offset_ms(), want, "{text}");
        assert_eq!(!warnings.is_empty(), warned, "{text}: {warnings:?}");
    }
}
