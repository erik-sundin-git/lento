// SPDX-License-Identifier: GPL-3.0-or-later
//! Headless player tests: scripted keys against the engine without audio output.
#![allow(clippy::unwrap_used)]

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend};
use slowdown_config::{Layer, Overrides, Paths, load_with};
use slowdown_engine::{Engine, Params, PlayState};
use slowdown_session::{Session, Store};
use slowdown_types::{Pitch, Speed};

use super::actions::{Action, View, from_key, plan};
use super::screen::{LineScreen, Screen, render, status_line};
use super::{Init, Keys, run_loop, start};
use crate::args::Global;
use crate::exit::CliError;
use crate::sess::SessionCtx;

struct Script(VecDeque<KeyEvent>);

impl Script {
    fn new(keys: &str) -> Self {
        Script(
            keys.chars()
                .map(|c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE))
                .collect(),
        )
    }
}

impl Keys for Script {
    fn next(&mut self, _: Duration) -> Result<Option<KeyEvent>, CliError> {
        // A short pause lets the engine apply the previous command.
        std::thread::sleep(Duration::from_millis(30));
        self.0
            .pop_front()
            .map(Some)
            .ok_or_else(|| CliError::Other("script ended".into()))
    }
}

fn wav(dir: &Path, secs: u32) -> PathBuf {
    let (rate, n) = (8000u32, 8000 * secs);
    let mut b = Vec::new();
    b.extend_from_slice(b"RIFF");
    b.extend_from_slice(&(36 + n * 2).to_le_bytes());
    b.extend_from_slice(b"WAVEfmt ");
    b.extend_from_slice(&16u32.to_le_bytes());
    for v in [1u16, 1] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b.extend_from_slice(&rate.to_le_bytes());
    b.extend_from_slice(&(rate * 2).to_le_bytes());
    for v in [2u16, 16] {
        b.extend_from_slice(&v.to_le_bytes());
    }
    b.extend_from_slice(b"data");
    b.extend_from_slice(&(n * 2).to_le_bytes());
    b.extend((0..n).flat_map(|i| (((i % 80) as i16 - 40) * 100).to_le_bytes()));
    let p = dir.join("song.wav");
    std::fs::write(&p, b).unwrap();
    p
}

fn view() -> View {
    View {
        state: PlayState::Paused,
        pos: 12.0,
        duration: 60.0,
        speed: Speed::NORMAL,
        pitch: Pitch::ZERO,
        a: None,
        b: None,
        region: None,
        looping: false,
        session: Session::default(),
        msg: String::new(),
    }
}

struct Run {
    dir: tempfile::TempDir,
    song: PathBuf,
    sctx: Option<SessionCtx>,
    engine: Engine,
    view: View,
    warning: Option<String>,
}

fn play(keys: &str, no_session: bool) -> Run {
    play_with(keys, no_session, |_, _| {})
}

fn play_with(keys: &str, no_session: bool, prep: impl FnOnce(&Path, &Path)) -> Run {
    let dir = tempfile::tempdir().unwrap();
    let song = wav(dir.path(), 30);
    let sessions = dir.path().join("sessions");
    let paths = Paths {
        config_file: dir.path().join("c.toml"),
        session_dir: sessions.clone(),
    };
    prep(&sessions, &song);
    let env = |k: &str| (k == "SLOWDOWN_SESSION_DIR").then(|| sessions.display().to_string());
    let cfg = load_with(
        &Overrides {
            config: None,
            flags: Layer::default(),
        },
        Some(&paths),
        env,
    )
    .unwrap()
    .config;
    let g = Global {
        verbose: 0,
        quiet: 0,
        json: false,
        config: None,
        no_session,
        session: None,
        relink: false,
        quality: None,
        progress: crate::args::Progress::Never,
        no_color: true,
    };
    let sctx = SessionCtx::open(&g, &cfg, &song).unwrap();
    let (engine, mut events) = start(Params::default()).unwrap();
    let mut v = view();
    v.session = sctx.as_ref().map(|c| c.session.clone()).unwrap_or_default();
    let init = Init {
        path: song.clone(),
        start: None,
        paused: true,
    };
    let mut screen = LineScreen::new(Vec::new());
    let mut script = Script::new(keys);
    let warning = run_loop(
        &engine,
        &mut events,
        &mut script,
        &mut screen,
        &mut v,
        sctx.as_ref(),
        &init,
    )
    .unwrap();
    Run {
        warning,
        dir,
        song,
        sctx,
        engine,
        view: v,
    }
}

fn wait_for(engine: &Engine, f: impl Fn(&slowdown_engine::PlayerSnapshot) -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(3);
    while Instant::now() < end {
        if f(&engine.snapshot()) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

#[test]
fn a_and_b_set_the_loop() {
    // Seek with the keys between the two points: `.` is not usable with no markers, so
    // move the playhead by Right (+2 s) before B.
    let mut v = view();
    v.pos = 3.0;
    let p = plan(
        &mut v,
        from_key(KeyEvent::new(KeyCode::Char('['), KeyModifiers::NONE)).unwrap(),
    );
    assert!(p.commands.is_empty());
    v.pos = 8.0;
    let p = plan(&mut v, Action::SetB);
    assert_eq!(p.commands.len(), 1);
    let r = v.region.unwrap();
    assert_eq!((r.a().secs(), r.b().secs()), (3.0, 8.0));
    assert!(v.looping);
    let off = plan(&mut v, Action::ToggleLoop);
    assert_eq!(
        off.commands,
        vec![slowdown_engine::Command::SetLooping(false)]
    );
    plan(&mut v, Action::ClearLoop);
    assert!(v.region.is_none());
    plan(&mut v, Action::SetA);
    plan(&mut v, Action::SetB);
    v.looping = false;
    plan(&mut v, Action::PlayFromLoopStart);
    assert!(v.looping, "PlayFromA turns looping on");
    // The loop also reaches the engine and is saved with the session.
    let r = play("[]q", false);
    assert!(r.view.region.is_some() && r.view.looping);
}

#[test]
fn keys_markers_and_pedals() {
    let mut v = view();
    v.session.add_marker(20.0, 60.0, None);
    assert_eq!(plan(&mut v, Action::GotoMarker(1)).commands.len(), 1);
    assert!(plan(&mut v, Action::GotoMarker(5)).commands.is_empty());
    assert_eq!(v.msg, "no such marker");
    let k = |c, m| from_key(KeyEvent::new(c, m));
    let none = KeyModifiers::NONE;
    assert_eq!(k(KeyCode::PageDown, none), Some(Action::TogglePlay));
    assert_eq!(k(KeyCode::PageUp, none), Some(Action::PlayFromLastStart));
    // SPEC-GUI-020: plain 1-9 and `b` are not ours; Ctrl/Alt+n is marker n.
    assert_eq!(k(KeyCode::Char('1'), none), None);
    assert_eq!(k(KeyCode::Char('b'), none), None);
    assert_eq!(
        k(KeyCode::Char('3'), KeyModifiers::CONTROL),
        Some(Action::GotoMarker(3))
    );
    assert_eq!(
        k(KeyCode::Up, KeyModifiers::CONTROL),
        Some(Action::PitchReset)
    );
    assert_eq!(
        k(KeyCode::Char('0'), KeyModifiers::CONTROL),
        Some(Action::SpeedReset)
    );
    // End to end: Space plays, `m` adds a marker.
    let r = play(" mq", true);
    assert!(wait_for(&r.engine, |s| s.state == PlayState::Playing));
    assert_eq!(r.view.session.markers.len(), 1);
}

#[test]
fn speed_and_pitch_steps_clamp() {
    let mut v = view();
    plan(&mut v, Action::SpeedStep(-5.0));
    plan(&mut v, Action::PitchStep(-100));
    assert_eq!((v.speed.percent(), v.pitch.total_cents()), (95.0, -100));
    plan(&mut v, Action::SpeedStep(500.0));
    assert_eq!(v.speed.percent(), 200.0);
}

#[test]
fn quit_saves_the_session_and_no_session_does_not() {
    let r = play("-=-m[]q", false);
    let ctx = r.sctx.unwrap();
    let key = slowdown_session::fast_id(&r.song).unwrap();
    let store = Store::new(r.dir.path().join("sessions"));
    let s = store.open(&key).unwrap().session;
    assert!((s.playback.speed - 0.95).abs() < 1e-9);
    assert!((r.view.speed.ratio() - r.engine.snapshot().params.speed.ratio()).abs() < 1e-9);
    assert!(s.temp_loop.is_some());
    assert_eq!(s.markers.len(), 1);
    drop(ctx);
    let r = play("-q", true);
    assert!(!r.dir.path().join("sessions").exists());
}

#[test]
fn read_only_session_is_a_message_not_a_failure() {
    let r = play_with("sq", false, |sessions, song| {
        let store = Store::new(sessions.to_path_buf());
        let path = store
            .path_for(&slowdown_session::fast_id(song).unwrap())
            .unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"format":"slowdown-session","version":99}"#).unwrap();
    });
    assert!(r.warning.unwrap().contains("not saved"));
}

#[test]
fn status_line_and_minimal_frame() {
    let mut v = view();
    v.state = PlayState::Playing;
    v.speed = Speed::from_percent(70.0).value;
    assert_eq!(
        status_line(&v),
        "playing 0:12.0/1:00.0  70.0%  +0.00 st  no loop"
    );
    let mut out = Vec::new();
    let mut s = LineScreen::new(&mut out);
    s.draw(&v).unwrap();
    s.draw(&v).unwrap(); // unchanged: not redrawn
    drop(s);
    assert!(
        String::from_utf8(out)
            .unwrap()
            .starts_with("\r\x1b[Kplaying")
    );
    v.state = PlayState::Paused;
    v.speed = Speed::from_percent(80.0).value;
    let mut t = Terminal::new(TestBackend::new(40, 5)).unwrap();
    t.draw(|f| render(f, "song.wav", &v)).unwrap();
    insta::assert_snapshot!(t.backend(), @r#"
"song.wav                                "
"0:12.0 / 1:00.0  [paused]               "
"speed 80.0%  pitch +0.00 st  no loop    "
"                                        "
"                                        "
"#);
}
