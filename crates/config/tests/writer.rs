// SPDX-License-Identifier: GPL-3.0-or-later
//! The settings writer keeps comments and unknown keys (M3-11, SPEC-GUI-015).
#![allow(clippy::unwrap_used)] // Tests panic on purpose.

use lento_config::{Edit, EditValue, Overrides, load_with, write_edits};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn path(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("writer-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir.join("config.toml")
}

fn reload(p: &Path) -> lento_config::Loaded {
    let flags = Overrides {
        config: Some(p.to_path_buf()),
        ..Overrides::default()
    };
    load_with(&flags, None, |k| {
        (k == "LENTO_SESSION_DIR").then(|| "/tmp/s".to_owned())
    })
    .unwrap()
}

#[test]
fn edits_round_trip_and_keep_comments_and_unknown_keys() {
    let p = path("keep");
    fs::write(
        &p,
        "# my settings\n[gui]\nplayhead_offset_ms = 40 # tuned\nfuture_key = \"x\"\n\n[other]\nk = 1\n",
    )
    .unwrap();
    let edits = [
        Edit::new("gui", "theme", EditValue::Str("light".into())),
        Edit::new("gui", "ui_scale", EditValue::Float(1.25)),
        Edit::new("gui", "playhead_offset_ms", EditValue::Int(-30)),
        Edit::new("practice", "crossfade_ms", EditValue::Float(12.0)),
        Edit::new("practice", "nudge_ms", EditValue::Int(5)),
        Edit::new("practice", "count_in", EditValue::Int(4)),
        Edit::new("defaults", "quality", EditValue::Str("fast".into())),
    ];
    write_edits(&p, &edits).unwrap();
    let text = fs::read_to_string(&p).unwrap();
    assert!(text.contains("# my settings"), "{text}");
    assert!(text.contains("future_key = \"x\""), "{text}");
    assert!(text.contains("[other]"), "{text}");
    let c = reload(&p).config;
    assert_eq!(c.gui.theme.as_deref(), Some("light"));
    assert_eq!(c.gui.ui_scale, Some(1.25));
    assert_eq!(c.playhead_offset_ms(), -30);
    assert_eq!(c.practice.crossfade_ms, Some(12.0));
    assert_eq!(c.practice.nudge_ms, Some(5));
    assert_eq!(c.practice.count_in, Some(4));
    assert_eq!(c.file.quality.map(|q| q.name()), Some("fast"));
}

#[test]
fn a_missing_file_is_created_and_remove_deletes_a_key() {
    let p = path("new");
    write_edits(
        &p,
        &[Edit::new("gui", "theme", EditValue::Str("dark".into()))],
    )
    .unwrap();
    assert_eq!(reload(&p).config.gui.theme.as_deref(), Some("dark"));
    write_edits(&p, &[Edit::new("gui", "theme", EditValue::Remove)]).unwrap();
    assert_eq!(reload(&p).config.gui.theme, None);
}

#[test]
fn invalid_toml_is_an_error_and_the_file_is_left_alone() {
    let p = path("bad");
    fs::write(&p, "[gui\n").unwrap();
    assert!(write_edits(&p, &[Edit::new("gui", "theme", EditValue::Remove)]).is_err());
    assert_eq!(fs::read_to_string(&p).unwrap(), "[gui\n");
}

#[test]
fn out_of_range_practice_values_are_clamped_with_a_warning() {
    let p = path("clamp");
    fs::write(&p, "[practice]\ncrossfade_ms = 99\ncount_in = 20\n").unwrap();
    let l = reload(&p);
    assert_eq!(l.config.practice.crossfade_ms, Some(20.0));
    assert_eq!(l.config.practice.count_in, Some(8));
    assert!(!l.warnings.is_empty());
}

#[test]
fn a_scalar_section_is_an_error_and_an_inline_table_is_edited() {
    let p = path("shapes");
    fs::write(&p, "gui = 3\n").unwrap();
    let e = Edit::new("gui", "theme", EditValue::Str("dark".into()));
    assert!(write_edits(&p, std::slice::from_ref(&e)).is_err());
    assert_eq!(fs::read_to_string(&p).unwrap(), "gui = 3\n");
    fs::write(&p, "gui = { ui_scale = 1.5 }\n").unwrap();
    write_edits(&p, &[e]).unwrap();
    let c = reload(&p).config;
    assert_eq!(c.gui.theme.as_deref(), Some("dark"));
    assert_eq!(c.gui.ui_scale, Some(1.5));
}

#[test]
fn a_missing_directory_is_created_and_no_temp_file_is_left() {
    let p = path("deep").parent().unwrap().join("a/b/config.toml");
    write_edits(&p, &[Edit::new("practice", "count_in", EditValue::Int(2))]).unwrap();
    let names: Vec<_> = fs::read_dir(p.parent().unwrap())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names, ["config.toml"]);
}

#[test]
fn rewind_on_stop_is_read_written_and_clamped() {
    let p = path("rewind");
    let e = Edit::new("playback", "rewind_on_stop", EditValue::Float(2.5));
    write_edits(&p, &[e]).unwrap();
    assert_eq!(reload(&p).config.playback.rewind_on_stop, Some(2.5));
    fs::write(&p, "[playback]\nrewind_on_stop = 99\n").unwrap();
    let l = reload(&p);
    assert_eq!(l.config.playback.rewind_on_stop, Some(60.0));
    assert!(!l.warnings.is_empty());
}
