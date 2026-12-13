// SPDX-License-Identifier: GPL-3.0-or-later
//! Format v1 freeze for 1.0 (M6-08): `fixtures/session-v1-full.json` sets every field.
use super::*;
use serde_json::Value;

const FULL: &str = include_str!("../fixtures/session-v1-full.json");

fn full() -> Session {
    serde_json::from_str(FULL).unwrap()
}

#[test]
fn v1_full_file_loads_with_every_value_as_written() {
    let s = full();
    assert_eq!((s.format.as_str(), s.version), (FORMAT, CURRENT_VERSION));
    assert_eq!(s.id.fast_id.as_deref(), Some("b3f0123456789abc"));
    assert_eq!(s.id.size, Some(4194304));
    assert_eq!(s.media.duration_s, Some(215.5));
    assert_eq!(s.playback.speed, 0.75);
    assert_eq!(s.playback.pitch_semitones, -2);
    assert_eq!(s.playback.channel_mode, ChannelMode::Swap);
    assert!(!s.playback.formant && s.playback.bypass);
    assert_eq!(s.eq.bands[0].gain_db, 4.5);
    assert_eq!(s.temp_loop.as_ref().unwrap().slot, Some(9));
    assert_eq!(s.loops[0].trainer.as_ref().unwrap().step, 0.125);
    assert_eq!(s.loops[0].personal_best, Some(0.625));
    assert_eq!(s.active_loop.as_deref(), Some("l1"));
    assert_eq!(s.markers[0].color.as_deref(), Some("#ff8800"));
    assert_eq!(s.tempo.as_ref().unwrap().beats_per_bar, 3);
    assert_eq!(s.practice.gap_in_beats(), Some(4.0));
    assert_eq!(s.trainer.repeats, 4);
    assert_eq!((s.position_s, s.start_point_s), (41.5, 5.5));
    assert_eq!(s.notes, "practice the bridge");
    assert!(s.loop_owns_settings);
    assert_eq!(s.playlist.tracks.len(), 2);
    assert!(!s.playlist.auto_advance && s.playlist.loop_playlist);
    assert_eq!(s.stems.model.as_deref(), Some("htdemucs"));
    assert_eq!(s.stems.get("vocals").unwrap().gain_db, -6.5);
    assert_eq!(s.stems.presets[0].name, "No vocals");
    assert_eq!(s.updated.as_deref(), Some("2026-12-01T10:00:00Z"));
    assert!(s.extra.is_empty());
}

/// Serialising must reproduce exactly the fixture's JSON: a renamed, removed or added Rust
/// field (without a serde rename) changes this and fails.
#[test]
fn v1_full_file_serialises_back_to_the_same_json() {
    let want: Value = serde_json::from_str(FULL).unwrap();
    assert_eq!(serde_json::to_value(full()).unwrap(), want);
}

#[test]
fn v1_full_file_save_then_load_round_trips() {
    let st = Store::new(tmp("v1full"));
    let s = full();
    st.save("goldenv1", &s).unwrap();
    let o = st.open("goldenv1").unwrap();
    assert_eq!(o.status, Status::Loaded);
    let mut back = o.session;
    back.updated = s.updated.clone(); // save stamps the time
    assert_eq!(back, s);
}

#[test]
fn v1_unknown_extra_fields_are_kept_and_round_trip() {
    let mut v: Value = serde_json::from_str(FULL).unwrap();
    v["future_top"] = 7.into();
    v["playback"]["future_play"] = "x".into();
    v["loops"][0]["future_loop"] = true.into();
    let s: Session = serde_json::from_value(v.clone()).unwrap();
    assert_eq!(s.extra["future_top"], 7);
    assert_eq!(s.playback.extra["future_play"], "x");
    assert_eq!(s.loops[0].extra["future_loop"], true);
    assert_eq!(serde_json::to_value(&s).unwrap(), v);
}

/// `playlist` and its tracks have no `extra`: unknown fields there are dropped today.
#[test]
fn v1_unknown_playlist_fields_are_ignored_not_kept() {
    let mut v: Value = serde_json::from_str(FULL).unwrap();
    v["playlist"]["future_pl"] = 1.into();
    v["playlist"]["tracks"][0]["future_tr"] = 1.into();
    let s: Session = serde_json::from_value(v).unwrap();
    assert_eq!(
        serde_json::to_value(&s).unwrap(),
        serde_json::from_str::<Value>(FULL).unwrap()
    );
}
