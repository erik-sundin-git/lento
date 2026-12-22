// SPDX-License-Identifier: GPL-3.0-or-later
//! Q21: the playback settings (quality, loop crossfade, nudge step, pre-roll, count-in, playhead
//! offset) reach the engine and the view at run time and from the config at startup, and are
//! saved in order through the settings writer.

use std::time::{Duration, Instant};

use lento_control::Quality;
use lento_gui_qt::player::Setup;
use lento_gui_qt::settings::PlayValues;

use crate::player::{Rig, temp_dir, wav};

fn rig_with_song(name: &str) -> (Rig, std::path::PathBuf) {
    let dir = temp_dir(name);
    let song = wav(&dir, 4);
    let mut r = Rig::new(Setup::default());
    r.player.open(song);
    r.until("loaded", |p| p.shown().duration > 3.9);
    r.player.pause();
    (r, dir)
}

#[test]
fn quality_setting_reaches_the_engine_params() {
    let (mut r, dir) = rig_with_song("q21-quality");
    r.player.apply_playback("quality", 1.0);
    r.until("fast", |p| {
        p.engine().snapshot().params.quality == Quality::Fast
    });
    r.player.apply_playback("quality", 0.0);
    r.until("best", |p| {
        p.engine().snapshot().params.quality == Quality::Best
    });
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn crossfade_pre_roll_and_count_in_reach_the_engine_and_the_view() {
    let (mut r, dir) = rig_with_song("q21-practice");
    r.player.apply_playback("crossfade", 17.0);
    r.player.apply_playback("preroll", 2.5);
    r.player.apply_playback("countin", 4.0);
    assert_eq!(r.player.view().aux.pr.pre_roll, 2.5);
    assert_eq!(r.player.view().aux.pr.count_in, 4);
    r.until("engine loop settings", |p| {
        p.loop_seen()
            .is_some_and(|l| l.crossfade_ms == 17.0 && l.pre_roll == 2.5 && l.count_in == 4)
    });
    // Out of range values are clamped as egui's sliders do.
    r.player.apply_playback("crossfade", 99.0);
    r.until("clamped", |p| {
        p.loop_seen().is_some_and(|l| l.crossfade_ms == 20.0)
    });
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn nudge_step_and_playhead_offset_change_the_view_and_the_estimator() {
    let (mut r, dir) = rig_with_song("q21-nudge");
    r.player.apply_playback("nudge", 25.0);
    assert_eq!(r.player.view().aux.nudge_step, 0.025);
    r.player.apply_playback("offset", 40.0);
    assert_eq!(r.player.offset_ms(), 40);
    r.player.apply_playback("offset", 9999.0);
    assert_eq!(r.player.offset_ms(), 500);
    r.player.apply_playback("bogus", 1.0);
    r.player.apply_playback("nudge", f64::NAN);
    assert_eq!(
        r.player.view().aux.nudge_step,
        0.025,
        "bad input is ignored"
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn config_values_apply_at_startup() {
    let (mut r, dir) = rig_with_song("q21-startup");
    let cfg = dir.join("config.toml");
    std::fs::write(
        &cfg,
        "[defaults]\nquality = \"fast\"\n[practice]\ncrossfade_ms = 15\nnudge_ms = 50\n\
         pre_roll = 3\ncount_in = 2\n[gui]\nplayhead_offset_ms = -30\n",
    )
    .expect("write");
    let loaded = lento_config::load(&lento_config::Overrides {
        config: Some(cfg),
        ..Default::default()
    })
    .expect("load");
    let v = PlayValues::from_config(&loaded.config);
    assert_eq!((v.nudge_ms, v.count_in, v.offset_ms), (50, 2, -30));
    r.player
        .init_playback(&v, loaded.config.file.quality.is_some());
    assert_eq!(r.player.view().aux.nudge_step, 0.05);
    assert_eq!(r.player.offset_ms(), -30);
    assert_eq!(
        (
            r.player.view().aux.pr.pre_roll,
            r.player.view().aux.pr.count_in
        ),
        (3.0, 2)
    );
    r.until("engine has the config", |p| {
        p.engine().snapshot().params.quality == Quality::Fast
            && p.loop_seen()
                .is_some_and(|l| l.crossfade_ms == 15.0 && l.pre_roll == 3.0 && l.count_in == 2)
    });
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn playback_values_are_clamped_and_written_in_order() {
    let v = PlayValues::default()
        .with("crossfade", 1.0)
        .and_then(|v| v.with("nudge", 0.0))
        .and_then(|v| v.with("preroll", 99.0))
        .and_then(|v| v.with("countin", 20.0))
        .and_then(|v| v.with("offset", -900.0))
        .expect("valid keys");
    assert_eq!(
        (
            v.crossfade_ms,
            v.nudge_ms,
            v.pre_roll,
            v.count_in,
            v.offset_ms
        ),
        (5.0, 1, 10.0, 8, -500)
    );
    let dir = temp_dir("q21-write");
    let path = dir.join("config.toml");
    let first = PlayValues::default().with("quality", 1.0).expect("q");
    let second = first.with("nudge", 40.0).expect("n");
    lento_gui_qt::settings::write_async(path.clone(), first.edits(), |e| panic!("{e}"));
    lento_gui_qt::settings::write_async(path.clone(), second.edits(), |e| panic!("{e}"));
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        let t = std::fs::read_to_string(&path).unwrap_or_default();
        if t.contains("nudge_ms = 40") && t.contains("quality = \"fast\"") {
            break;
        }
        assert!(Instant::now() < end, "newest values missing: {t}");
        std::thread::sleep(Duration::from_millis(10));
    }
    let loaded = lento_config::load(&lento_config::Overrides {
        config: Some(path),
        ..Default::default()
    })
    .expect("reload");
    assert_eq!(PlayValues::from_config(&loaded.config), second);
    let _ = std::fs::remove_dir_all(dir);
}
