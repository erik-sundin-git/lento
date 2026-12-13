// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)] // Tests panic on purpose.
use lento_session::*;
use std::{fs, path::PathBuf};
mod v1_freeze;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("lento-sess-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn fresh_save_load_round_trip() {
    let st = Store::new(tmp("rt"));
    assert_eq!(st.open("abcdef").unwrap().status, Status::Fresh);
    let mut s = Session::default();
    s.playback.speed = 0.75;
    s.loops.push(Loop {
        id: "l1".into(),
        a: 62.1,
        b: 70.85,
        ..Default::default()
    });
    st.save("abcdef", &s).unwrap();
    assert!(st.dir().join("ab/abcdef.json").exists());
    let o = st.open("abcdef").unwrap();
    assert!(
        o.session
            .updated
            .as_deref()
            .is_some_and(|u| u.ends_with('Z') && u.len() == 20)
    );
    s.updated = o.session.updated.clone();
    assert_eq!((o.status, o.session), (Status::Loaded, s));
}

#[test]
fn leftover_temp_does_not_corrupt_and_is_replaced() {
    let st = Store::new(tmp("kill"));
    let mut s = Session {
        position_s: 5.0,
        ..Default::default()
    };
    st.save("abcdef", &s).unwrap();
    let p = st.path_for("abcdef").unwrap();
    let junk = p.with_file_name(".abcdef.1.0.tmp");
    fs::write(&junk, b"{\"format\": \"lento-ses").unwrap(); // killed mid-write
    let o = st.open("abcdef").unwrap();
    assert_eq!((o.status, o.session.position_s), (Status::Loaded, 5.0));
    s.position_s = 9.0;
    st.save("abcdef", &s).unwrap();

    assert_eq!(st.open("abcdef").unwrap().session.position_s, 9.0);
}

#[test]
fn corrupt_file_is_renamed_aside_with_timestamp() {
    let st = Store::new(tmp("corrupt"));
    let p = st.path_for("abcdef").unwrap();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    let mut asides = vec![];
    for _ in 0..2 {
        fs::write(&p, b"not json").unwrap();
        let o = st.open("abcdef").unwrap();
        assert_eq!(o.session, Session::default());
        let Status::Recovered(aside) = o.status else {
            panic!("not recovered")
        };
        let name = aside.file_name().unwrap().to_string_lossy().into_owned();
        assert!(name.starts_with("abcdef.json.corrupt-"), "{name}");
        assert!(aside.exists() && !p.exists());
        asides.push(aside);
    }
    assert_ne!(asides[0], asides[1]);
}

#[test]
fn unique_temp_names_and_stale_cleanup() {
    let st = Store::new(tmp("tmpnames"));
    let s = Session::default();
    st.save("abcdef", &s).unwrap();
    st.save("abcdef", &s).unwrap();
    let dir = st
        .path_for("abcdef")
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let stale = dir.join(".abcdef.1.0.tmp");
    let fresh = dir.join(".abcdef.2.0.tmp");
    let other = dir.join(".abxyz.1.0.tmp");
    for p in [&stale, &fresh, &other] {
        fs::write(p, b"{").unwrap();
    }
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(7200);
    for p in [&stale, &other] {
        fs::File::options()
            .write(true)
            .open(p)
            .unwrap()
            .set_modified(old)
            .unwrap();
    }
    st.open("abcdef").unwrap();
    assert!(!stale.exists() && fresh.exists() && other.exists());
    // no temp left from the saves themselves
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 3);
}

#[test]
fn partial_sections_get_neutral_defaults() {
    let st = Store::new(tmp("partial"));
    let p = st.path_for("abcdef").unwrap();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(
        &p,
        r#"{"format":"lento-session","version":1,"playback":{"newknob":true}}"#,
    )
    .unwrap();
    let o = st.open("abcdef").unwrap();
    assert_eq!(
        (o.session.playback.speed, o.session.playback.volume),
        (1.0, 1.0)
    );
    assert_eq!(o.session.playback.extra["newknob"], true);
}

#[test]
fn newer_version_is_read_only_and_never_overwritten() {
    let st = Store::new(tmp("newer"));
    let p = st.path_for("abcdef").unwrap();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    let text = r#"{"format":"lento-session","version":2,"position_s":3.0,"future":{"x":1}}"#;
    fs::write(&p, text).unwrap();
    let o = st.open("abcdef").unwrap();
    assert_eq!((&o.status, o.session.position_s), (&Status::ReadOnly, 3.0));
    assert!(matches!(
        st.save("abcdef", &o.session),
        Err(SessionError::ReadOnly)
    ));
    assert_eq!(fs::read_to_string(&p).unwrap(), text);
}

#[test]
fn unknown_fields_round_trip() {
    let st = Store::new(tmp("extra"));
    let p = st.path_for("abcdef").unwrap();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(
        &p,
        r#"{"format":"lento-session","version":1,"zzz":[1,2],
        "playback":{"speed":0.5,"newknob":true},"loops":[{"id":"l","a":1.0,"b":2.0,"color":"red"}],
        "markers":[{"id":"m","t":1.0,"label":"x","icon":"star"}]}"#,
    )
    .unwrap();
    let o = st.open("abcdef").unwrap();
    st.save("abcdef", &o.session).unwrap();
    let v: serde_json::Value = serde_json::from_slice(&fs::read(&p).unwrap()).unwrap();
    assert_eq!(v["zzz"], serde_json::json!([1, 2]));
    assert_eq!(v["playback"]["newknob"], true);
    assert_eq!(v["playback"]["speed"], 0.5);
    assert_eq!(v["loops"][0]["color"], "red");
    assert_eq!(v["markers"][0]["icon"], "star");
}

#[test]
fn env_override_and_bad_keys() {
    let dir = |vars: &'static [(&str, &str)]| {
        session_dir_from_env(move |k| vars.iter().find(|v| v.0 == k).map(|v| v.1.to_string()))
    };
    let both = &[("LENTO_SESSION_DIR", "/x/s"), ("XDG_DATA_HOME", "/d")];
    assert_eq!(dir(both), Some("/x/s".into()));
    assert_eq!(
        dir(&[("XDG_DATA_HOME", "/d")]),
        Some("/d/lento/sessions".into())
    );
    // empty and relative values are ignored; HOME fallback
    let rel = &[
        ("LENTO_SESSION_DIR", ""),
        ("XDG_DATA_HOME", "rel"),
        ("HOME", "/h"),
    ];
    assert_eq!(dir(rel), Some("/h/.local/share/lento/sessions".into()));
    assert_eq!(dir(&[]), None);
    let st = Store::new("/nonexistent");
    assert!(matches!(st.path_for("../x"), Err(SessionError::BadKey)));
}

#[test]
fn peek_reports_corrupt_and_touches_nothing() {
    let st = Store::new(tmp("peek"));
    let p = st.path_for("abcdef").unwrap();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    assert_eq!(st.peek("abcdef").unwrap().status, Status::Fresh);
    fs::write(&p, b"not json").unwrap();
    let junk = p.with_file_name(".abcdef.1.0.tmp");
    fs::write(&junk, b"x").unwrap();
    let o = st.peek("abcdef").unwrap();
    assert_eq!((o.status, o.session), (Status::Corrupt, Session::default()));
    assert_eq!(fs::read(&p).unwrap(), b"not json");
    assert!(junk.exists());
    assert_eq!(fs::read_dir(p.parent().unwrap()).unwrap().count(), 2);
}

/// SPEC-SESS-010 AC2: every stored field survives save and reopen exactly (times to 1 us).
#[test]
fn spec_sess_010_ac2_every_field_round_trips() {
    let st = Store::new(tmp("all"));
    let mut s = Session {
        playback: Playback {
            speed: 0.725,
            pitch_semitones: -2,
            cents: 15,
            volume: 0.5,
            stretch_quality: Some("fast".into()),
            bypass: true,
            formant: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let id = s.save_loop(62.123_456, 70.654_321, 300.0, Some("solo"), Some(0.6), true);
    s.recall_loop(&id, 300.0);
    s.temp_loop = Some(Loop {
        id: "temp".into(),
        a: 1.000_001,
        b: 2.000_002,
        enabled: true,
        ..Default::default()
    });
    s.add_marker(12.345_678, 300.0, Some("verse"));
    s.tempo = Some(TempoGrid {
        bpm: 97.25,
        downbeat_s: 0.123_456,
        beats_per_bar: 3,
        snap: true,
        snap_unit: Some("bar".into()),
        ..Default::default()
    });
    s.practice = Practice {
        pre_roll_s: 1.5,
        gap_s: 2.25,
        count_in_beats: 3,
        every_pass: true,
        ..Default::default()
    };
    s.trainer = Trainer {
        enabled: true,
        start_speed: 0.6,
        end_speed: 0.8,
        step: 2.5,
        repeats: 3,
        ..Default::default()
    };
    (s.position_s, s.start_point_s) = (101.000_001, 99.5);
    st.save("abcdef", &s).unwrap();
    let mut back = st.open("abcdef").unwrap().session;
    assert!(back.updated.take().is_some());
    assert_eq!(back, s);
}

#[test]
fn gap_unit_round_trips_and_old_files_load_as_seconds() {
    let st = Store::new(tmp("gap"));
    let mut s = Session::default();
    s.practice.set_gap(1.0, Some(2.0));
    st.save("g1", &s).unwrap();
    let p = st.open("g1").unwrap().session.practice;
    assert_eq!((p.gap_s, p.gap_in_beats()), (1.0, Some(2.0)));
    s.practice.set_gap(2.25, None);
    st.save("g1", &s).unwrap();
    let p = st.open("g1").unwrap().session.practice;
    assert_eq!((p.gap_s, p.gap_in_beats()), (2.25, None));
    let old: Practice = serde_json::from_str(r#"{"gap_s":1.5,"future":1}"#).unwrap();
    assert_eq!((old.gap_s, old.gap_in_beats()), (1.5, None));
    assert!(old.extra.contains_key("future"));
}

/// M4-07: a file written by M3 (no v1 fields) loads unchanged, takes neutral defaults for the
/// new fields and re-saves with them.
#[test]
fn m3_file_migrates_additively() {
    let st = Store::new(tmp("m3"));
    let key = "abcdef";
    let path = st.path_for(key).unwrap();
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(
        &path,
        r#"{"format":"lento-session","version":1,"playback":{"speed":0.8,"volume":0.9},
        "loops":[{"id":"loop1","name":"A","a":1.0,"b":2.0,"speed_override":0.7}],
        "notes":"hi","future":true}"#,
    )
    .unwrap();
    let s = st.open(key).unwrap().session;
    assert_eq!(s.version, 1);
    assert_eq!(s.playback.speed, 0.8);
    assert_eq!(s.playback.balance, 0.0);
    assert!(
        s.playback.formant,
        "an old file has no formant field: on (SPEC-PLAY-030 AC6)"
    );
    assert_eq!(s.playback.channel_mode, ChannelMode::Stereo);
    assert_eq!(s.loops[0].personal_best, None);
    assert!(!s.loop_owns_settings);
    st.save(key, &s).unwrap();
    let again = fs::read_to_string(&path).unwrap();
    assert!(again.contains("\"balance\"") && again.contains("\"future\""));
    assert_eq!(st.open(key).unwrap().session.loops, s.loops);
}

#[test]
fn v1_fields_round_trip() {
    let st = Store::new(tmp("v1f"));
    let mut s = Session::default();
    s.playback.balance = 25.0;
    s.playback.channel_mode = ChannelMode::Swap;
    s.playback.rewind_on_stop_s = 5.0;
    s.eq.preamp_db = -3.0;
    s.loop_owns_settings = true;
    s.save_loop(1.0, 2.0, 50.0, None, None, false);
    s.loops[0].eq = Some(Eq {
        bypass: true,
        ..Default::default()
    });
    s.loops[0].trainer_reached = Some(0.85);
    s.loops[0].personal_best = Some(0.9);
    st.save("abcdef", &s).unwrap();
    let mut back = st.open("abcdef").unwrap().session;
    back.updated = None;
    assert_eq!(back, s);
}

/// SPEC-LOOP-020 AC4: with "loop owns settings" on, a loop stores and restores pitch and EQ;
/// with it off, recall restores neither.
#[test]
fn loop_owns_settings_stores_and_restores_pitch_and_eq() {
    let mut s = lento_session::Session::default();
    s.playback.pitch_semitones = 3;
    s.playback.cents = -20;
    s.eq.preamp_db = -4.0;
    let plain = s.save_loop(1.0, 2.0, 100.0, None, None, false);
    s.loop_owns_settings = true;
    let owned = s.save_loop(3.0, 4.0, 100.0, None, None, false);
    s.playback.pitch_semitones = 0;
    s.eq.preamp_db = 0.0;
    let r = s.recall_loop(&owned, 100.0).unwrap();
    assert_eq!((r.pitch_semitones, r.cents), (Some(3), Some(-20)));
    assert_eq!(r.eq.map(|e| e.preamp_db), Some(-4.0));
    assert_eq!(s.recall_loop(&plain, 100.0).unwrap().pitch_semitones, None);
    s.loop_owns_settings = false;
    assert_eq!(s.recall_loop(&owned, 100.0).unwrap().eq, None);
}

/// Imported loops with an empty or non-finite A/B are dropped.
#[test]
fn import_drops_invalid_loops() {
    let mut src = lento_session::Session::default();
    src.save_loop(1.0, 2.0, 100.0, None, None, false);
    let json = src
        .export_loops_json()
        .replacen("\"b\": 2.0", "\"b\": 0.5", 1);
    let mut dst = lento_session::Session::default();
    assert_eq!(dst.import_loops_json(&json).unwrap(), (0, 0));
    assert!(dst.loops.is_empty());
}

/// M4-R: files and folders from before the rename to Lento still work.
#[test]
fn legacy_slowdown_format_and_dir_are_adopted() {
    let root = std::env::temp_dir().join(format!("lento-legacy-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let d = Dir(root);
    fs::create_dir_all(d.path().join("slowdown/sessions")).unwrap();
    fs::write(d.path().join("slowdown/sessions/x"), b"1").unwrap();
    let lento = d.path().join("lento");
    adopt_legacy_dir(&lento);
    assert!(lento.join("sessions/x").exists() && !d.path().join("slowdown").exists());
    fs::create_dir_all(d.path().join("slowdown")).unwrap();
    adopt_legacy_dir(&lento); // the new folder exists: nothing moves
    assert!(d.path().join("slowdown").exists());

    let mut s = Session::default();
    s.save_loop(1.0, 2.0, 10.0, None, None, false);
    let pack = s
        .export_loops_json()
        .replace(LOOPS_FORMAT, "slowdown-loops");
    assert_eq!(Session::default().import_loops_json(&pack).unwrap(), (1, 0));
}

struct Dir(PathBuf);
impl Dir {
    fn path(&self) -> &std::path::Path {
        &self.0
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// M4-R: a session written as "slowdown-session" opens, and saving writes "lento-session".
#[test]
fn legacy_session_format_opens_and_resaves_as_lento() {
    let st = Store::new(tmp("legacy"));
    let p = st.path_for("abcdef").unwrap();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(
        &p,
        r#"{"format":"slowdown-session","version":1,"position_s":3.0}"#,
    )
    .unwrap();
    let o = st.open("abcdef").unwrap();
    assert_eq!(o.session.position_s, 3.0);
    st.save("abcdef", &o.session).unwrap();
    assert!(
        fs::read_to_string(&p)
            .unwrap()
            .contains("\"lento-session\"")
    );
}

/// SPEC-PLAY-030 AC6: formant preservation is on for a new session; a stored `false` stays.
#[test]
fn formant_is_on_by_default_and_a_stored_off_is_kept() {
    assert!(lento_session::Session::default().playback.formant);
    let off: lento_session::Playback = serde_json::from_str(r#"{"formant":false}"#).unwrap();
    assert!(!off.formant);
    let none: lento_session::Playback = serde_json::from_str("{}").unwrap();
    assert!(none.formant);
}

#[test]
fn stem_mix_survives_save_and_open() {
    let st = Store::new(tmp("stems"));
    let mut s = Session::default();
    s.stems.model = Some("model-x".into());
    s.stems.set_gain("choir", -4.0);
    s.stems.set_solo("pad", true);
    save_preset(&mut s.stems, "mine");
    st.save("abcdef", &s).unwrap();
    let o = st.open("abcdef").unwrap().session;
    assert_eq!(o.stems, s.stems);
    assert_eq!(o.stems.presets[0].name, "mine");
}
