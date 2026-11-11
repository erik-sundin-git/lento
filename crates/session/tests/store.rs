// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)] // Tests panic on purpose.
use slowdown_session::*;
use std::{fs, path::PathBuf};

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("slowdown-sess-{}-{name}", std::process::id()));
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
    fs::write(p.with_extension("json.tmp"), b"{\"format\": \"slowdown-ses").unwrap(); // killed mid-write
    let o = st.open("abcdef").unwrap();
    assert_eq!((o.status, o.session.position_s), (Status::Loaded, 5.0));
    s.position_s = 9.0;
    st.save("abcdef", &s).unwrap();
    assert!(!p.with_extension("json.tmp").exists());
    assert_eq!(st.open("abcdef").unwrap().session.position_s, 9.0);
}

#[test]
fn corrupt_file_is_renamed_aside() {
    let st = Store::new(tmp("corrupt"));
    let p = st.path_for("abcdef").unwrap();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    for n in 1..=2 {
        fs::write(&p, b"not json").unwrap();
        let o = st.open("abcdef").unwrap();
        assert_eq!(o.session, Session::default());
        let aside = p.with_extension(format!("json.corrupt-{n}"));
        assert_eq!(o.status, Status::Recovered(aside.clone()));
        assert!(aside.exists() && !p.exists());
    }
}

#[test]
fn newer_version_is_read_only_and_never_overwritten() {
    let st = Store::new(tmp("newer"));
    let p = st.path_for("abcdef").unwrap();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    let text = r#"{"format":"slowdown-session","version":2,"position_s":3.0,"future":{"x":1}}"#;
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
        r#"{"format":"slowdown-session","version":1,"zzz":[1,2],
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
    let env = |k: &str| match k {
        "SLOWDOWN_SESSION_DIR" => Some("/x/s".to_string()),
        "XDG_DATA_HOME" => Some("/d".to_string()),
        _ => None,
    };
    assert_eq!(session_dir_from_env(env), Some("/x/s".into()));
    let env = |k: &str| (k == "XDG_DATA_HOME").then(|| "/d".to_string());
    assert_eq!(
        session_dir_from_env(env),
        Some("/d/slowdown/sessions".into())
    );
    let st = Store::new("/nonexistent");
    assert!(matches!(st.path_for("../x"), Err(SessionError::BadKey)));
}
