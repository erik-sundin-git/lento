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
