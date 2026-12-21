// SPDX-License-Identifier: GPL-3.0-or-later
//! The `[gui]` panel-state keys of the window shell (M4-14).
#![allow(clippy::unwrap_used)] // Tests panic on purpose.

use lento_config::{Edit, EditValue, Overrides, load_with, write_edits};
use std::{fs, path::PathBuf};

#[test]
fn panel_state_keys_round_trip() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("panels");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let p = dir.join("config.toml");
    let edits = [
        Edit::new("gui", "sidebar", EditValue::Str("open".into())),
        Edit::new("gui", "drawer", EditValue::Str("closed".into())),
        Edit::new("gui", "drawer_tab", EditValue::Str("eq".into())),
    ];
    write_edits(&p, &edits).unwrap();
    let flags = Overrides {
        config: Some(p),
        ..Overrides::default()
    };
    let loaded = load_with(&flags, None, |k| {
        (k == "LENTO_SESSION_DIR").then(|| "/tmp/s".to_owned())
    })
    .unwrap();
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    let g = loaded.config.gui;
    assert_eq!(g.sidebar.as_deref(), Some("open"));
    assert_eq!(g.drawer.as_deref(), Some("closed"));
    assert_eq!(g.drawer_tab.as_deref(), Some("eq"));
}

#[test]
fn eq_presets_round_trip() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("presets");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let p = dir.join("config.toml");
    fs::write(
        &p,
        "# mine\n[gui]\ntheme = \"dark\"\n\n[eq.presets.rock]\nbands = [1,2,3,4,5,6,7,8,9,10]\n",
    )
    .unwrap();
    let bands: Vec<f64> = (0..10).map(|i| f64::from(i) - 4.5).collect();
    write_edits(&p, &[Edit::preset(3, "Bright", -2.5, &bands)]).unwrap();
    write_edits(&p, &[Edit::preset(3, "Bright 2", -3.0, &bands)]).unwrap();
    let text = fs::read_to_string(&p).unwrap();
    assert!(
        text.contains("# mine") && text.contains("[eq.presets.3]"),
        "{text}"
    );
    let flags = Overrides {
        config: Some(p),
        ..Overrides::default()
    };
    let c = load_with(&flags, None, |k| {
        (k == "LENTO_SESSION_DIR").then(|| "/tmp/s".to_owned())
    })
    .unwrap();
    assert!(c.warnings.is_empty(), "{:?}", c.warnings);
    let got = c.config.eq_preset("3").unwrap();
    assert_eq!((got.name.as_str(), got.preamp_db), ("Bright 2", -3.0));
    assert_eq!(got.bands[0], -4.5);
    assert_eq!(c.config.eq_preset("rock").unwrap().bands[9], 10.0);
    assert!(c.config.eq_preset("4").is_none());
}

#[test]
fn gui_language_defaults_to_auto_and_round_trips() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("language");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let p = dir.join("config.toml");
    let load = |p: &PathBuf| {
        let flags = Overrides {
            config: Some(p.clone()),
            ..Overrides::default()
        };
        load_with(&flags, None, |k| {
            (k == "LENTO_SESSION_DIR").then(|| "/tmp/s".to_owned())
        })
        .unwrap()
    };
    fs::write(&p, "# empty\n").unwrap();
    // Unset means `auto`.
    assert_eq!(load(&p).config.gui.language, None);
    let e = Edit::new("gui", "language", EditValue::Str("sv".into()));
    write_edits(&p, &[e]).unwrap();
    let loaded = load(&p);
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    assert_eq!(loaded.config.gui.language.as_deref(), Some("sv"));
}

#[test]
fn first_run_hint_key_round_trips_and_defaults_to_unset() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("first-run");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let p = dir.join("config.toml");
    let load = |p: &PathBuf| {
        let flags = Overrides {
            config: Some(p.clone()),
            ..Overrides::default()
        };
        load_with(&flags, None, |k| {
            (k == "LENTO_SESSION_DIR").then(|| "/tmp/s".to_owned())
        })
        .unwrap()
    };
    fs::write(&p, "[gui]\ntheme = \"dark\"\n").unwrap();
    assert_eq!(load(&p).config.gui.first_run_hint, None);
    write_edits(
        &p,
        &[Edit::new("gui", "first_run_hint", EditValue::Bool(false))],
    )
    .unwrap();
    let loaded = load(&p);
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    assert_eq!(loaded.config.gui.first_run_hint, Some(false));
}

#[test]
fn panel_width_keys_round_trip() {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("panel-widths");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let p = dir.join("config.toml");
    fs::write(&p, "[gui]\ntheme = \"dark\"\n").unwrap();
    write_edits(
        &p,
        &[
            Edit::new("gui", "sidebar_width", EditValue::Float(300.0)),
            Edit::new("gui", "drawer_width", EditValue::Float(420.0)),
        ],
    )
    .unwrap();
    let flags = Overrides {
        config: Some(p),
        ..Overrides::default()
    };
    let loaded = load_with(&flags, None, |k| {
        (k == "LENTO_SESSION_DIR").then(|| "/tmp/s".to_owned())
    })
    .unwrap();
    assert!(loaded.warnings.is_empty(), "{:?}", loaded.warnings);
    assert_eq!(loaded.config.gui.sidebar_width, Some(300.0));
    assert_eq!(loaded.config.gui.drawer_width, Some(420.0));
}
