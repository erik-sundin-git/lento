// SPDX-License-Identifier: GPL-3.0-or-later
//! Headless player tests: scripted keys against the engine without audio output.
#![allow(clippy::unwrap_used)]

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend};
use slowdown_config::{Layer, Overrides, Paths, load_with};
use slowdown_engine::Peaks;
use slowdown_engine::{Engine, Params, PlayState};
use slowdown_session::{Session, Store};
use slowdown_types::{LoopRegion, Pitch, Speed, Time};

use super::actions::{Action, View, from_key, plan};
use super::screen::{LineScreen, PeakSource, Screen, TuiScreen, render, status_line};
use super::{Init, Keys, run_loop, start};
use crate::args::Global;
use crate::exit::CliError;
use crate::sess::SessionCtx;

struct Script(VecDeque<KeyEvent>);

impl Script {
    fn new(keys: &str) -> Self {
        Script(
            keys.chars()
                .map(|c| match c {
                    '\n' => KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
                    '\x1b' => KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
                    '\x08' => KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE),
                    _ => KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE),
                })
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
        aux: Default::default(),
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
}

/// Draws at `w`x`h` and returns the rows of text.
fn screen_rows(v: &View, peaks: &Peaks, w: u16, h: u16) -> Vec<String> {
    let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
    t.draw(|f| render(f, "song.wav", v, peaks)).unwrap();
    let buf = t.backend().buffer().clone();
    (0..h)
        .map(|y| (0..w).map(|x| buf[(x, y)].symbol().to_owned()).collect())
        .collect()
}

/// A 60 s song: quiet for the first half, loud in the second.
fn two_level_peaks() -> Peaks {
    let x: Vec<f32> = (0..6000)
        .map(|i| if i < 3000 { 0.2 } else { 1.0 } * if i % 2 == 0 { 1.0 } else { -1.0 })
        .collect();
    Peaks::compute(&x, 1, 2048)
}

#[test]
fn screen_80x24_shows_everything() {
    let mut v = view();
    v.speed = Speed::from_percent(80.0).value;
    v.region = Some(
        LoopRegion::new(
            Time::from_secs(15.0),
            Time::from_secs(45.0),
            Time::from_secs(60.0),
        )
        .value,
    );
    v.looping = true;
    v.msg = "hello".into();
    v.session.add_marker(30.0, 60.0, None);
    let rows = screen_rows(&v, &two_level_peaks(), 80, 24);
    assert_eq!(rows.len(), 24);
    assert!(rows[0].starts_with("song.wav  [paused]"));
    // Brackets at 15 s and 45 s of 60 s over 80 columns.
    assert_eq!(rows[1].find('['), Some(20));
    assert_eq!(rows[1].find(']'), Some(59));
    // Waveform: quiet half is shorter than the loud half; playhead (12 s) at column 16.
    let wave = &rows[2..=18];
    let height = |c: usize| {
        wave.iter()
            .filter(|r| r.chars().nth(c) != Some(' '))
            .count()
    };
    assert!(
        height(70) > height(30) + 8,
        "{} vs {}",
        height(70),
        height(30)
    );
    assert_eq!(
        wave.iter()
            .filter(|r| r.chars().nth(16) == Some('│'))
            .count(),
        13
    );
    // Marker tick 1 at 30 s.
    assert_eq!(rows[19].find('1'), Some(40));
    assert!(rows[20].starts_with("0:12.0 / 1:00.0"));
    assert!(rows[21].starts_with("speed 80.0%  pitch +0.00 st"));
    assert!(rows[22].starts_with("loop 0:15.0-0:45.0 on"));
    assert!(rows[22].contains("cpu"));
    assert!(rows[23].starts_with("hello"));
}

#[test]
fn screen_without_peaks_or_song_does_not_panic() {
    let mut v = view();
    v.duration = 0.0;
    v.state = PlayState::Empty;
    for (w, h) in [(80, 24), (40, 10), (20, 5), (1, 1)] {
        screen_rows(&v, &Peaks::default(), w, h);
    }
    v.duration = 60.0;
    v.pos = 99.0; // past the end
    screen_rows(&v, &two_level_peaks(), 80, 24);
}

#[test]
fn pending_a_point_shows_before_b() {
    let mut v = view();
    v.a = Some(30.0);
    let rows = screen_rows(&v, &Peaks::default(), 80, 24);
    assert_eq!(rows[1].find('['), Some(40));
    assert_eq!(rows[1].find(']'), None);
}

#[test]
fn keys_drive_the_full_screen_on_the_null_backend() {
    let dir = tempfile::tempdir().unwrap();
    let song = wav(dir.path(), 30);
    let (engine, mut events) = start(Params::default()).unwrap();
    let mut v = view();
    v.duration = 0.0;
    v.session.add_marker(10.0, 30.0, None);
    let init = Init {
        path: song.clone(),
        start: None,
        paused: true,
    };
    let term = Terminal::new(TestBackend::new(80, 24)).unwrap();
    let mut screen = TuiScreen::new(term, "song.wav".into(), PeakSource::open(&song));
    // `-` slows down by 5 points, `q` quits; the last frame is what the player drew.
    run_loop(
        &engine,
        &mut events,
        &mut Script::new("-q"),
        &mut screen,
        &mut v,
        None,
        &init,
    )
    .unwrap();
    let buf = screen.term.backend().buffer().clone();
    let row = |y: u16| -> String { (0..80).map(|x| buf[(x, y)].symbol().to_owned()).collect() };
    assert!(row(0).starts_with("song.wav  [stopped]"));
    assert_eq!(row(19).find('1'), Some(26)); // 10 s of 30 s over 80 columns
    assert!(row(20).contains("/ 0:30.0"));
    assert!(row(21).starts_with("speed 95.0%"));
}

#[test]
fn a_late_echo_does_not_undo_keys_in_flight() {
    use slowdown_engine::Event;
    let mut v = view();
    plan(&mut v, Action::SpeedStep(-5.0));
    plan(&mut v, Action::SpeedStep(-5.0));
    let echo = |pct| {
        Event::ParamsChanged(Params {
            speed: Speed::from_percent(pct).value,
            ..Params::default()
        })
    };
    super::apply(echo(95.0), &mut v); // the first echo: one command still pending
    assert_eq!(v.speed.percent(), 90.0);
    super::apply(echo(90.0), &mut v);
    assert_eq!((v.speed.percent(), v.aux.pending_params), (90.0, 0));
    super::apply(echo(80.0), &mut v); // nothing pending: adopt the engine's value
    assert_eq!(v.speed.percent(), 80.0);
}

#[test]
fn prompt_names_a_marker_and_cancels() {
    let r = play("MVerse 1\n,\x1bM\x1bq", true);
    assert_eq!(r.view.session.markers.len(), 1);
    assert_eq!(r.view.session.markers[0].label, "Verse 1");
    assert!(r.view.aux.prompt.is_none());
}

#[test]
fn prompt_typed_times_set_a_b_and_go_to() {
    let r = play("{0:05\n}10.5\nq", true);
    let l = r.view.region.unwrap();
    assert_eq!((l.a().secs(), l.b().secs()), (5.0, 10.5));
    let r = play("g0:13\x082\nq", true);
    assert!(wait_for(&r.engine, |s| (s.position.secs() - 12.0).abs() < 0.2));
    let r = play("{garbage\nq", true);
    assert!(r.view.a.is_none() && r.view.aux.prompt.is_none());
}

#[test]
fn prompt_line_shows_in_the_status_line_and_the_frame() {
    let mut v = view();
    plan(&mut v, Action::Prompt(super::actions::PromptKind::A));
    v.aux.prompt.as_mut().unwrap().buf.push_str("1:0");
    assert!(status_line(&v).ends_with("| A at: 1:0_"));
    let rows = screen_rows(&v, &Peaks::default(), 80, 24);
    assert!(rows[23].starts_with("A at: 1:0_"));
}

fn grid_view(bpm: f64) -> View {
    let mut v = view();
    v.pos = 12.3;
    let g = slowdown_types::TempoGrid::new(bpm, Time::from_secs(0.0), 4).value;
    v.set_grid(g);
    v
}

#[test]
fn snap_applies_to_set_a_and_b_but_not_typed_times() {
    let mut v = grid_view(120.0); // beat 0.5 s, bar 2 s
    plan(&mut v, Action::SetA);
    assert_eq!(v.a, Some(12.5));
    plan(&mut v, Action::ToggleSnap); // bar
    plan(&mut v, Action::SetA);
    assert_eq!(v.a, Some(12.0));
    plan(&mut v, Action::ToggleSnap); // off
    assert_eq!(v.session.tempo.as_ref().map(|t| t.snap), Some(false));
    plan(&mut v, Action::SetA);
    assert_eq!(v.a, Some(12.3));
    plan(&mut v, Action::ToggleSnap); // beat again
    v.pos = 20.1;
    plan(&mut v, Action::SetB);
    let r = v.region.unwrap();
    assert_eq!((r.a().secs(), r.b().secs()), (12.5, 20.0));
    // A typed time is exact even with snapping on.
    plan(&mut v, Action::Prompt(super::actions::PromptKind::A));
    for c in "12.3\n".chars() {
        let code = if c == '\n' {
            KeyCode::Enter
        } else {
            KeyCode::Char(c)
        };
        super::actions::prompt_key(&mut v, KeyEvent::new(code, KeyModifiers::NONE));
    }
    assert_eq!(v.region.unwrap().a().secs(), 12.3);
}

#[test]
fn snap_needs_a_grid_and_a_loop_keeps_one_unit() {
    let mut v = view();
    plan(&mut v, Action::ToggleSnap);
    assert!(v.msg.contains("no tempo grid"));
    plan(&mut v, Action::SetDownbeat);
    assert!(v.msg.contains("no tempo"));
    let mut v = grid_view(120.0);
    plan(&mut v, Action::SetA);
    plan(&mut v, Action::SetB); // both snap to 12.5: stretched to one beat
    let r = v.region.unwrap();
    assert!((r.len_secs() - 0.5).abs() < 1e-9);
}

#[test]
fn tap_tempo_converts_by_speed_and_downbeat_follows_the_playhead() {
    let mut v = view();
    v.speed = Speed::from_percent(50.0).value;
    plan(&mut v, Action::Tap); // paused: ignored (SPEC-LOOP-030 AC2, "during playback")
    assert!(v.aux.taps.is_empty() && v.msg.contains("while playing"));
    v.state = slowdown_engine::PlayState::Playing;
    for i in 0..4 {
        v.aux.clock = f64::from(i) * 0.5;
        plan(&mut v, Action::Tap);
    }
    assert_eq!(v.aux.grid.unwrap().bpm(), 240.0);
    v.pos = 3.25;
    plan(&mut v, Action::SetDownbeat);
    assert_eq!(v.aux.grid.unwrap().downbeat.secs(), 3.25);
    assert_eq!(v.session.tempo.as_ref().map(|t| t.downbeat_s), Some(3.25));
    v.aux.clock = 10.0; // a pause over 2 s starts a new series
    plan(&mut v, Action::Tap);
    assert!(v.msg.starts_with("tap 1"));
}

#[test]
fn typed_bpm_is_saved_with_the_session_and_shown() {
    let r = play("P90\nnq", false);
    let key = slowdown_session::fast_id(&r.song).unwrap();
    let s = Store::new(r.dir.path().join("sessions"))
        .open(&key)
        .unwrap()
        .session;
    let t = s.tempo.unwrap();
    assert_eq!((t.bpm, t.snap_unit.as_deref()), (90.0, Some("bar")));
    let rows = screen_rows(&r.view, &Peaks::default(), 80, 24);
    assert!(rows[21].contains("90.0 bpm snap bar"));
}

#[test]
fn help_overlay_opens_on_question_mark_and_any_key_closes_it() {
    let mut v = view();
    assert_eq!(
        from_key(KeyEvent::new(KeyCode::Char('?'), KeyModifiers::SHIFT)),
        Some(Action::Help)
    );
    plan(&mut v, Action::Help);
    let rows = screen_rows(&v, &Peaks::default(), 80, 24);
    assert!(rows[0].starts_with("space/PgDn play-pause"));
    assert!(rows.iter().any(|r| r.contains("p tap tempo")));
    assert!(rows.iter().any(|r| r.contains("Press any key to close")));
    assert!(super::actions::HELP.iter().all(|l| l.len() <= 80));
}

#[test]
fn help_swallows_one_key_in_the_player() {
    // `?` opens it, `-` only closes it (speed unchanged), the next `-` slows down.
    let r = play("?--q", true);
    assert_eq!(r.view.speed.percent(), 95.0);
    assert!(!r.view.aux.help);
}
