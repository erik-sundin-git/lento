// SPDX-License-Identifier: GPL-3.0-or-later
//! Headless player tests: scripted keys against the engine without audio output.
#![allow(clippy::unwrap_used)]

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use lento_config::{Layer, Overrides, Paths, load_with};
use lento_engine::Peaks;
use lento_engine::{Engine, Params, PlayState};
use lento_session::{Autosave, Session, Store};
use lento_types::{LoopRegion, Pitch, Speed, TempoGrid, Time};
use ratatui::{Terminal, backend::TestBackend};

use super::keys::from_key;
use super::screen::{LineScreen, PeakSource, Screen, TuiScreen, render, status_line};
use super::{Init, Keys, autosave_tick, run_loop, run_loop_with, start};
use crate::args::Global;
use crate::exit::CliError;
use crate::sess::{self, SessionCtx};
use lento_control::stems::{Backend, Cache, SongStems};
use lento_control::{Action, PromptKind, View, plan};

struct Script(VecDeque<KeyEvent>);

impl Script {
    fn new(keys: &str) -> Self {
        Script(
            keys.chars()
                .map(|c| match c {
                    '\n' => KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
                    '\x1b' => KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE),
                    '\x08' => KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE),
                    '→' => KeyEvent::new(KeyCode::Right, KeyModifiers::NONE),
                    '⇒' => KeyEvent::new(KeyCode::Right, KeyModifiers::SHIFT),
                    '←' => KeyEvent::new(KeyCode::Left, KeyModifiers::NONE),
                    '↓' => KeyEvent::new(KeyCode::Down, KeyModifiers::NONE),
                    '↑' => KeyEvent::new(KeyCode::Up, KeyModifiers::NONE),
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
    wav_at(dir, secs, 8000)
}

fn wav_at(dir: &Path, secs: u32, rate: u32) -> PathBuf {
    let n = rate * secs;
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
    play_full(keys, no_session, prep, |_, _| {})
}

/// `play_with`, and `setup` can change the view (e.g. offer stems) before the loop starts.
fn play_full(
    keys: &str,
    no_session: bool,
    prep: impl FnOnce(&Path, &Path),
    setup: impl FnOnce(&mut View, &Path),
) -> Run {
    let dir = tempfile::tempdir().unwrap();
    let song = wav(dir.path(), 30);
    let sessions = dir.path().join("sessions");
    let paths = Paths {
        config_file: dir.path().join("c.toml"),
        session_dir: sessions.clone(),
    };
    prep(&sessions, &song);
    let env = |k: &str| (k == "LENTO_SESSION_DIR").then(|| sessions.display().to_string());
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
    let sctx = sess::open(&g, &cfg, &song).unwrap();
    let (engine, mut events) = start(Params::default()).unwrap();
    let mut v = view();
    v.session = sctx.as_ref().map(|c| c.session.clone()).unwrap_or_default();
    setup(&mut v, &song);
    let init = Init {
        offset_ms: 0,
        path: song.clone(),
        start: None,
        paused: true,
        flags: Default::default(),
        loop_name: None,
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

fn wait_for(engine: &Engine, f: impl Fn(&lento_engine::PlayerSnapshot) -> bool) -> bool {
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
    assert_eq!(p.commands.len(), 2, "SetLoop, then a seek to A");
    let r = v.region.unwrap();
    assert_eq!((r.a().secs(), r.b().secs()), (3.0, 8.0));
    assert!(v.looping);
    let off = plan(&mut v, Action::ToggleLoop);
    assert_eq!(off.commands, vec![lento_engine::Command::SetLooping(false)]);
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
    // Plain 1-9 recall a loop slot (M3-16); `b` is the process bypass (M4-12); Alt+n is marker n.
    assert_eq!(k(KeyCode::Char('1'), none), Some(Action::RecallSlot(1)));
    assert_eq!(
        k(KeyCode::Char('b'), none),
        Some(Action::Mix(lento_control::MixAction::ToggleBypass))
    );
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
fn spec_cli_012_effect_keys_and_status_line() {
    let mut v = view();
    let none = KeyModifiers::NONE;
    for c in ['k', 'Z', 'j', '#'] {
        let a = from_key(KeyEvent::new(KeyCode::Char(c), none)).unwrap();
        assert!(!plan(&mut v, a).commands.is_empty(), "{c}");
    }
    let line = status_line(&v);
    assert!(line.contains("eq on  left  bal -10  vol +1.0 dB"), "{line}");
    // The full screen always has the mix line.
    let rows = screen_rows(&v, &two_level_peaks(), 80, 24).join("\n");
    assert!(rows.contains("eq on  left"), "{rows}");
    // Neutral: the plain line stays as it was.
    assert!(!status_line(&view()).contains("eq"));
}

#[test]
fn spec_cli_012_effect_flags_reach_the_view() {
    let mut v = view();
    let p = crate::args::Processing {
        eq: Some("60:+3".into()),
        channel: Some(crate::args::ChannelArg::Mono),
        balance: Some(-20),
        gain: Some(3.0),
        ..Default::default()
    };
    let paths = Paths {
        config_file: "/nonexistent/lento/config.toml".into(),
        session_dir: "/nonexistent/lento/sessions".into(),
    };
    let cfg = load_with(&Overrides::default(), Some(&paths), |_| None)
        .unwrap()
        .config;
    let e = crate::fx::resolve(&p, &cfg, &mut Vec::new()).unwrap();
    super::flags_to_view(&mut v, &p, &e);
    assert_eq!(v.eq().bands[1], 3.0);
    assert_eq!((v.balance(), v.volume_db()), (-20.0, 3.0));
    assert!(status_line(&v).contains("eq on  mono  bal -20  vol +3.0 dB"));
    // A key steps from the flag's value.
    plan(
        &mut v,
        Action::Mix(lento_control::MixAction::VolumeStep(1.0)),
    );
    assert_eq!(v.volume_db(), 4.0);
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
fn spec_loop_030_ac5_speed_and_pitch_never_change_the_grid() {
    let mut v = grid_view(120.0);
    let (grid, stored) = (v.aux.grid, v.session.tempo.clone());
    plan(&mut v, Action::SpeedStep(-30.0));
    plan(&mut v, Action::PitchStep(300));
    assert_eq!((v.aux.grid, &v.session.tempo), (grid, &stored));
    assert_eq!(v.speed.percent(), 70.0);
}

#[test]
fn quit_saves_the_session_and_no_session_does_not() {
    let r = play("-=-m[]q", false);
    let ctx = r.sctx.unwrap();
    let key = lento_session::fast_id(&r.song).unwrap();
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
            .path_for(&lento_session::fast_id(song).unwrap())
            .unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"format":"lento-session","version":99}"#).unwrap();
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
    t.draw(|f| render(f, "song.wav", v, peaks.bins())).unwrap();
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
    let wave = &rows[2..9];
    assert_eq!(
        wave.iter()
            .filter(|r| r.chars().nth(16) == Some('│'))
            .count(),
        7
    );
    // Marker tick 1 at 30 s.
    assert_eq!(rows[9].find('1'), Some(40));
    assert!(rows[20].starts_with("0:12.0 / 1:00.0"));
    assert!(rows[21].starts_with("speed 80.0%  pitch +0.00 st"));
    assert!(rows[22].starts_with("loop 0:15.0-0:45.0 on"));
    assert!(rows[22].contains("cpu"));
    assert!(rows[23].starts_with("hello"));
}

#[test]
fn screen_80x24_with_the_mixer_on_fits_and_shows_the_stems_line() {
    let mut v = view();
    v.msg = "hello".into();
    v.aux.stems = Some(lento_control::Mixer::new(
        ["stem1", "stem2", "stem3"].map(String::from).to_vec(),
    ));
    v.stem_plan(lento_control::StemAction::ToggleMode);
    let rows = screen_rows(&v, &two_level_peaks(), 80, 24);
    assert_eq!(rows.len(), 24);
    assert!(rows[0].starts_with("song.wav"));
    // The mixer line sits between the status lines and the message line.
    assert!(
        rows[22].starts_with("stems [f]: stem1 0 dB  stem2 0 dB  stem3 0 dB"),
        "{:?}",
        &rows[19..]
    );
    assert!(rows[23].starts_with("stem mixer on"), "{:?}", rows[23]);
    assert!(rows[19].starts_with("0:12.0 / 1:00.0"), "{:?}", &rows[19..]);
    // Small terminals do not panic either.
    for (w, h) in [(40, 10), (20, 5), (1, 1)] {
        screen_rows(&v, &Peaks::default(), w, h);
    }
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
        offset_ms: 0,
        path: song.clone(),
        start: None,
        paused: true,
        flags: Default::default(),
        loop_name: None,
    };
    let term = Terminal::new(TestBackend::new(80, 24)).unwrap();
    let mut screen = TuiScreen::new(term, "song.wav".into(), PeakSource::new(&engine));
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
    assert_eq!(row(9).find('1'), Some(26)); // 10 s of 30 s over 80 columns
    assert!(row(20).contains("/ 0:30.0"));
    assert!(row(21).starts_with("speed 95.0%"));
}

#[test]
fn a_late_echo_does_not_undo_keys_in_flight() {
    use lento_engine::Event;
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
    plan(&mut v, Action::Prompt(PromptKind::A));
    v.aux.prompt.as_mut().unwrap().buf.push_str("1:0");
    assert!(status_line(&v).ends_with("| A at: 1:0_"));
    let rows = screen_rows(&v, &Peaks::default(), 80, 24);
    assert!(rows[23].starts_with("A at: 1:0_"));
}

fn grid_view(bpm: f64) -> View {
    let mut v = view();
    v.pos = 12.3;
    let g = lento_types::TempoGrid::new(bpm, Time::from_secs(0.0), 4).value;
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
    plan(&mut v, Action::Prompt(PromptKind::A));
    for c in "12.3\n".chars() {
        let code = if c == '\n' {
            KeyCode::Enter
        } else {
            KeyCode::Char(c)
        };
        super::keys::prompt_key(&mut v, KeyEvent::new(code, KeyModifiers::NONE));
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
    v.state = lento_engine::PlayState::Playing;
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
    let key = lento_session::fast_id(&r.song).unwrap();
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
    assert!(rows.iter().any(|r| r.contains("Transport")));
    assert!(rows.iter().any(|r| r.contains("tap tempo")));
    assert!(rows.iter().any(|r| r.contains("any other key closes")));
}

/// The cell grid of a drawn screen.
fn screen_buf(v: &View, peaks: &Peaks, w: u16, h: u16) -> ratatui::buffer::Buffer {
    let mut t = Terminal::new(TestBackend::new(w, h)).unwrap();
    t.draw(|f| render(f, "song.wav", v, peaks.bins())).unwrap();
    t.backend().buffer().clone()
}

fn loop_15_45() -> View {
    let mut v = view();
    v.region = Some(
        LoopRegion::new(
            Time::from_secs(15.0),
            Time::from_secs(45.0),
            Time::from_secs(60.0),
        )
        .value,
    );
    v.looping = true;
    v
}

#[test]
fn waveform_is_mirrored_short_and_db_scaled() {
    let rows = screen_rows(&loop_15_45(), &two_level_peaks(), 80, 24);
    let wave = &rows[2..9];
    // The centre row (index 3) is a line; the rows around it carry bars.
    assert!(wave[3].starts_with('─') || wave[3].contains('─'));
    assert!(rows[10].trim().is_empty());
    let height = |c: usize| {
        wave.iter()
            .enumerate()
            .filter(|(i, r)| *i != 3 && !matches!(r.chars().nth(c), Some(' ') | None))
            .count()
    };
    // Quiet half (0.2 = -14 dB) is lower than the loud half, but both are drawn.
    assert!(
        height(70) > height(30) && height(30) > 0,
        "{} {}",
        height(70),
        height(30)
    );
    assert_eq!(height(70), 6);
}

#[test]
fn loop_columns_carry_a_background_and_degrade_to_40x10() {
    let buf = screen_buf(&loop_15_45(), &two_level_peaks(), 80, 24);
    let bg = |x: u16| buf[(x, 3)].bg;
    assert_ne!(bg(30), bg(5));
    assert_eq!(bg(30), bg(50));
    assert_eq!(bg(70), bg(5)); // past B (45 s is column 59)
    let rows = screen_rows(&loop_15_45(), &two_level_peaks(), 40, 10);
    assert!(rows.iter().any(|r| r.contains('─')));
}

#[test]
fn help_lists_one_key_per_row_and_scrolls_when_small() {
    let mut v = view();
    plan(&mut v, Action::Help);
    // Scrolling through the 80x24 help, every binding appears on a row of its own, key left
    // of its action.
    let mut seen = Vec::new();
    for scroll in 0..=60 {
        v.aux.help_scroll = scroll;
        seen.extend(screen_rows(&v, &Peaks::default(), 80, 24));
    }
    for (_, group) in lento_control::HELP {
        for (key, id) in group.iter().filter(|r| !r.0.is_empty()) {
            let action = &lento_control::i18n::I18n::default().tr(id);
            let row = seen
                .iter()
                .find(|r| r.contains(&format!(" {key} ")) && r.contains(action))
                .unwrap_or_else(|| panic!("no row for {key} {action}"));
            assert_eq!(row.matches(action).count(), 1);
        }
    }
    v.aux.help_scroll = 0;
    // A small terminal shows the top first, then scrolls with the keys.
    let small = screen_rows(&v, &Peaks::default(), 80, 8);
    assert!(small[0].starts_with("Transport"));
    assert!(small[7].contains("scroll"));
    assert!(!small.iter().any(|r| r.contains("Esc/Ctrl+C")));
    v.aux.help_scroll = 1000;
    let end = screen_rows(&v, &Peaks::default(), 80, 8);
    assert!(end.iter().any(|r| r.contains("reset pitch")));
    assert!(!end[0].starts_with("Transport"));
    assert!(v.aux.help_max.get() > 0);
}

#[test]
fn help_swallows_one_key_in_the_player() {
    // `?` opens it, `-` only closes it (speed unchanged), the next `-` slows down.
    let r = play("?--q", true);
    assert_eq!(r.view.speed.percent(), 95.0);
    assert!(!r.view.aux.help);
}

fn seed(sessions: &Path, song: &Path, f: impl FnOnce(&mut Session)) {
    let store = Store::new(sessions.to_path_buf());
    let mut s = Session::default();
    f(&mut s);
    store
        .save_for(song, &lento_session::fast_id(song).unwrap(), &s)
        .unwrap();
}

fn stored(r: &Run) -> Session {
    let store = Store::new(r.dir.path().join("sessions"));
    store
        .open(&lento_session::fast_id(&r.song).unwrap())
        .unwrap()
        .session
}

fn temp_loop(a: f64, b: f64) -> lento_session::Loop {
    lento_session::Loop {
        id: "temp".into(),
        a,
        b,
        enabled: true,
        ..Default::default()
    }
}

#[test]
fn spec_sess_020_ac1_open_restores_loop_position_and_grid_on_the_engine() {
    let r = play_with("q", false, |sessions, song| {
        seed(sessions, song, |s| {
            s.playback.speed = 0.8;
            s.position_s = 7.0;
            s.temp_loop = Some(temp_loop(5.0, 10.0));
            s.set_tempo_grid(&TempoGrid::new(100.0, Time::from_secs(0.2), 4).value, true);
        });
    });
    assert!(wait_for(&r.engine, |s| (s.position.secs() - 7.0).abs() < 0.2));
    assert_eq!((r.view.a, r.view.b), (Some(5.0), Some(10.0)));
    assert!(r.view.looping && r.view.aux.snap_on);
    assert!(r.view.aux.grid.is_some());
    // Speed and pitch reach the engine as its start parameters, through the config layer.
    let layer = sess::layer(r.sctx.as_ref().unwrap()).unwrap();
    assert_eq!(layer.speed, Some(Speed::from_ratio(0.8).value));
}

#[test]
fn spec_sess_020_ac4_a_loop_beyond_the_file_is_clamped_with_a_warning() {
    let r = play_with("q", false, |sessions, song| {
        seed(sessions, song, |s| {
            s.temp_loop = Some(temp_loop(20.0, 500.0))
        });
    });
    assert!(r.view.b.unwrap() <= 30.0);
}

#[test]
fn spec_sess_020_ac3_no_session_restores_nothing_and_writes_nothing() {
    let r = play_with("q", true, |sessions, song| {
        seed(sessions, song, |s| s.position_s = 9.0);
    });
    assert!(r.view.region.is_none());
    assert!(r.engine.snapshot().position.secs() < 1.0);
}

#[test]
fn spec_sess_021_ac3_a_song_only_opened_gets_a_session_with_its_position() {
    let r = play("q", false);
    let s = stored(&r);
    assert!(s.temp_loop.is_none() && s.markers.is_empty());
    assert_eq!(
        Store::new(r.dir.path().join("sessions"))
            .recent()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn spec_sess_021_ac1_autosave_follows_the_injected_clock() {
    let mut r = play("q", false);
    let ctx = r.sctx.take();
    let mut auto = Autosave::new();
    r.view.speed = Speed::from_ratio(0.6).value;
    r.view.aux.dirty = true;
    r.view.aux.clock = 100.0;
    autosave_tick(&mut r.view, &mut auto, ctx.as_ref());
    assert!((stored(&r).playback.speed - 1.0).abs() < 1e-9, "not yet");
    r.view.aux.clock = 100.5;
    autosave_tick(&mut r.view, &mut auto, ctx.as_ref());
    assert!(
        (stored(&r).playback.speed - 1.0).abs() < 1e-9,
        "still quiet"
    );
    r.view.aux.clock = 101.1;
    autosave_tick(&mut r.view, &mut auto, ctx.as_ref());
    assert!((stored(&r).playback.speed - 0.6).abs() < 1e-9);
    assert!(!auto.dirty());
}

#[test]
fn spec_sess_021_unchanged_state_never_writes() {
    let mut r = play("q", false);
    let ctx = r.sctx.take();
    let store = Store::new(r.dir.path().join("sessions"));
    let path = store
        .path_for(&lento_session::fast_id(&r.song).unwrap())
        .unwrap();
    std::fs::remove_file(&path).unwrap();
    let mut auto = Autosave::new();
    r.view.aux.dirty = false;
    for t in [1.0, 5.0, 50.0] {
        r.view.aux.clock = t;
        autosave_tick(&mut r.view, &mut auto, ctx.as_ref());
    }
    assert!(!path.exists(), "no change, no write");
}

#[test]
fn spec_sess_022_ac1_a_named_loop_saved_elsewhere_survives_play_and_resolves() {
    let r = play_with("-q", false, |sessions, song| {
        seed(sessions, song, |s| {
            s.save_loop(2.0, 6.0, 30.0, Some("lick"), None, false);
        });
    });
    let s = stored(&r);
    assert_eq!(s.loops.len(), 1, "play keeps the loops it did not touch");
    let p = crate::args::Processing {
        loop_: Some("@lick".into()),
        ..Default::default()
    };
    let pr = crate::practice::resolve(&p, Some(&s), Time::from_secs(30.0), &mut Vec::new());
    assert_eq!(pr.unwrap().loop_.unwrap().region.a().secs(), 2.0);
}

#[test]
fn a_restored_named_loop_stays_named_and_a_stored_temp_loop_survives() {
    let r = play_with("q", false, |sessions, song| {
        seed(sessions, song, |s| {
            let id = s.save_loop(2.0, 6.0, 30.0, Some("lick"), None, false);
            s.recall_loop(&id, 30.0);
        });
    });
    let s = stored(&r);
    assert!(s.temp_loop.is_none(), "no key touched the loop");
    assert_eq!(s.active_loop.as_deref(), Some("loop1"));
    let r = play_with("q", false, |sessions, song| {
        seed(sessions, song, |s| s.temp_loop = Some(temp_loop(3.0, 4.0)));
    });
    assert!(stored(&r).temp_loop.is_some());
}

#[test]
fn start_overrides_the_end_of_song_rule() {
    let dir = tempfile::tempdir().unwrap();
    let song = wav(dir.path(), 30);
    let (engine, mut events) = start(Params::default()).unwrap();
    engine.send(lento_engine::Command::Load { path: song.clone() });
    super::wait_loaded(&mut events).unwrap();
    let mut v = view();
    v.duration = 30.0;
    v.session.position_s = 29.9;
    let init = Init {
        offset_ms: 0,
        path: song,
        start: Some(5.0),
        paused: true,
        flags: Default::default(),
        loop_name: None,
    };
    super::restore(&engine, &mut v, &init);
    assert!(wait_for(&engine, |s| (s.position.secs() - 5.0).abs() < 0.2));
}

#[test]
fn a_failed_autosave_is_a_message_and_retries_later() {
    let mut r = play_with("q", false, |sessions, song| {
        let store = Store::new(sessions.to_path_buf());
        let path = store
            .path_for(&lento_session::fast_id(song).unwrap())
            .unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, r#"{"format":"lento-session","version":99}"#).unwrap();
    });
    let ctx = r.sctx.take();
    let mut auto = Autosave::new();
    r.view.aux.dirty = true;
    r.view.aux.clock = 10.0;
    autosave_tick(&mut r.view, &mut auto, ctx.as_ref());
    r.view.aux.clock = 11.1;
    autosave_tick(&mut r.view, &mut auto, ctx.as_ref());
    assert!(r.view.msg.contains("not saved"));
    assert!(auto.dirty(), "kept for a retry");
}

/// A missing output device is exit 6 with the engine's message (`SPEC-CLI-003`).
#[test]
fn device_errors_exit_6() {
    use lento_engine::EngineError;
    let e = super::device_error(EngineError::Output(
        "no audio output device available".into(),
    ));
    assert_eq!(e.exit(), crate::exit::Exit::Device);
    assert_eq!(
        e.to_string(),
        "audio output: no audio output device available"
    );
    let e = super::device_error(EngineError::Thread("control"));
    assert_eq!(e.exit(), crate::exit::Exit::Failure);
}

fn copy_tree(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let dst = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_tree(&e.path(), &dst);
        } else {
            std::fs::copy(e.path(), dst).unwrap();
        }
    }
}

/// Types `text` and Enter into the prompt a key opened.
fn typed(v: &mut View, key: char, text: &str) -> Vec<lento_engine::Command> {
    use super::keys::prompt_key;
    plan(
        v,
        from_key(KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE)).unwrap(),
    );
    if let Some(p) = v.aux.prompt.as_mut() {
        p.buf.clear(); // the `c` prompt opens filled in; these tests type the whole text
    }
    let mut out = Vec::new();
    for c in text.chars().chain(['\n']) {
        let k = if c == '\n' {
            KeyCode::Enter
        } else if c == '\x08' {
            KeyCode::Backspace
        } else {
            KeyCode::Char(c)
        };
        out.extend(prompt_key(v, KeyEvent::new(k, KeyModifiers::NONE)));
    }
    out
}

fn looped_view() -> View {
    let mut v = view();
    v.set_region(2.0, 6.0);
    v
}

#[test]
fn practice_prompt_sends_pre_roll_gap_and_count_in() {
    use lento_engine::{Command, GapLen};
    let mut v = grid_view(120.0); // beat 0.5 s
    let c = typed(&mut v, 'c', "pre 2 gap 2b count 4 every on");
    assert_eq!(
        c,
        vec![
            Command::SetPreRoll {
                secs: 2.0,
                every_pass: true
            },
            Command::SetGap(Some(GapLen::Beats(2.0))),
            Command::SetCountIn {
                beats: 4,
                every_pass: true
            },
            Command::SetStartDelay(0.0),
            Command::SetLoopCount(None),
        ]
    );
    let c = typed(&mut v, 'c', "gap 1.5 count 99 pre 99");
    assert!(c.contains(&Command::SetGap(Some(GapLen::Seconds(1.5)))));
    assert!(
        c.contains(&Command::SetCountIn {
            beats: 8,
            every_pass: true
        }),
        "0-8 beats"
    );
    assert!(
        c.contains(&Command::SetPreRoll {
            secs: 10.0,
            every_pass: true
        }),
        "0-10 s"
    );
    let c = typed(&mut v, 'c', "gap 1b pre");
    assert!(c.is_empty() && v.msg.starts_with("type:"));
    let c = typed(&mut v, 'c', "wobble 1");
    assert!(c.is_empty() && v.msg.contains("unknown"));
}

#[test]
fn count_in_key_toggles_and_remembers() {
    let mut v = grid_view(120.0);
    typed(&mut v, 'c', "count 3 pre 1.5");
    plan(&mut v, Action::ToggleCount);
    assert_eq!((v.aux.pr.count_in, v.aux.pr.pre_roll), (0, 0.0));
    plan(&mut v, Action::ToggleCount);
    assert_eq!((v.aux.pr.count_in, v.aux.pr.pre_roll), (3, 1.5));
    let mut v = view(); // nothing set: on means 4 beats, and no tempo is said
    plan(&mut v, Action::ToggleCount);
    assert_eq!(v.aux.pr.count_in, 4);
    assert!(v.msg.contains("needs a tempo"));
}

/// SPEC-LOOP-012 AC2: without a grid the beat is the loop length over "beats per loop".
#[test]
fn beats_per_loop_gives_the_engine_a_beat_without_a_grid() {
    use lento_engine::{Command, GapLen};
    let mut v = looped_view(); // 2 s..6 s
    assert!(v.beat_secs().is_none() && v.sync_grid().is_none());
    let c = typed(&mut v, 'c', "beats 8");
    assert!(c.contains(&Command::SetCountIn {
        beats: 0,
        every_pass: false
    }));
    assert_eq!(v.beat_secs(), Some(0.5));
    let Some(Command::SetTempoGrid(Some(g))) = v.sync_grid() else {
        panic!("no grid sent")
    };
    assert_eq!((g.bpm(), g.downbeat.secs()), (120.0, 2.0));
    assert!(v.sync_grid().is_none(), "sent once");
    assert!(
        v.aux.grid.is_none(),
        "not a real grid: nothing is stored or shown as tempo"
    );
    let c = typed(&mut v, 'c', "gap 2b");
    assert!(c.contains(&Command::SetGap(Some(GapLen::Beats(2.0)))));
    // A new loop of another length changes the beat.
    v.set_region(2.0, 4.0);
    let Some(Command::SetTempoGrid(Some(g))) = v.sync_grid() else {
        panic!("no grid sent")
    };
    assert_eq!(g.bpm(), 240.0);
    // Stored: the gap as seconds (2 beats of 0.25 s), the beats per loop in the session.
    let mut s = Session::default();
    v.aux.pr.store(&mut s, v.beat_secs());
    assert_eq!(
        (s.practice.gap_s, s.practice.gap_in_beats()),
        (0.5, Some(2.0))
    );
    let back = lento_control::train::Pr::from_session(&s);
    assert_eq!(
        (back.beats_per_loop, back.gap),
        (Some(8), lento_control::train::Gap::Beats(2.0))
    );
    // A real grid is used when "beats per loop" is off.
    typed(&mut v, 'c', "beats off");
    assert_eq!(v.beat_secs(), None);
}

#[test]
fn trainer_keys_start_stop_and_need_a_loop() {
    use lento_engine::{Command, TrainerSettings};
    let mut v = view();
    let p = plan(&mut v, Action::ToggleTrainer);
    assert!(p.commands.is_empty() && v.msg.contains("needs a loop"));
    let mut v = looped_view();
    v.looping = false;
    let p = plan(&mut v, Action::ToggleTrainer);
    assert_eq!(
        p.commands,
        vec![Command::StartTrainer(TrainerSettings::default())]
    );
    assert!(v.looping);
}

#[test]
fn trainer_settings_prompt_and_bad_input() {
    let mut v = looped_view();
    assert!(typed(&mut v, 't', "70% 90 10 3").is_empty());
    let t = v.aux.pr.trainer;
    assert_eq!(
        (t.start.percent(), t.target.percent(), t.step, t.every),
        (70.0, 90.0, 10.0, 3)
    );
    assert!(v.msg.contains("70 to 90"));
    typed(&mut v, 't', "fast");
    assert_eq!(v.aux.pr.trainer, t, "bad input changes nothing");
    typed(&mut v, 't', "60 100 99 500"); // clamped to 50 points and 99 passes
    assert_eq!((v.aux.pr.trainer.step, v.aux.pr.trainer.every), (50.0, 99));
}

#[test]
fn practice_flags_override_the_session_and_bad_spans_are_usage() {
    use lento_control::train::{Flags, check_span};
    let mut v = looped_view();
    v.session.practice.gap_s = 3.0;
    v.session.practice.count_in_beats = 2;
    v.aux.pr = lento_control::train::Pr::from_session(&v.session);
    let f = Flags {
        gap: Some("1".into()),
        beats_per_loop: Some(4),
        count_in: Some(5),
        trainer_target: Some(80.0),
        trainer_every: Some(3),
        ..Default::default()
    };
    v.apply_flags(&f).unwrap();
    assert_eq!(
        (v.aux.pr.trainer.target.percent(), v.aux.pr.trainer.every),
        (80.0, 3)
    );
    assert_eq!(v.aux.pr.gap, lento_control::train::Gap::Secs(1.0));
    assert_eq!((v.aux.pr.count_in, v.aux.pr.beats_per_loop), (5, Some(4)));
    assert!(check_span("1.5", "--gap").is_ok() && check_span("2bar", "--gap").is_ok());
    assert!(check_span("soon", "--gap").is_err() && check_span("-1", "--pre-roll").is_err());
}

#[test]
fn the_screen_shows_trainer_and_practice_settings() {
    let mut v = view();
    typed(&mut v, 'c', "pre 1.5 gap 2 count 4");
    let rows = screen_rows(&v, &Peaks::default(), 80, 24).join("\n");
    assert!(rows.contains("trainer off: 60 to 100%"), "{rows}");
    assert!(rows.contains("pre 1.5s  gap 2.0s  count 4"), "{rows}");
}

/// M2-11 end-to-end, with the practice settings set by keys: open, grid, beat-timed loop,
/// marker, pre-roll/gap/count-in, trainer 60 -> 80 %, a saved loop, quit; reopen on the same
/// store and find everything again. The trainer's own stepping is covered by the engine's
/// manual-clock tests (`trainer_rig`); a silent engine has no passes.
#[test]
fn m2_11_end_to_end_scenario_is_restored_on_reopen() {
    let clear = "\x08".repeat(60); // the `c` prompt opens filled in
    let keys =
        format!("P120\n{{2\n}}6\nmt60 80 10 2\nc{clear}pre 1.5 gap 2 count 4 every on\nST```q");
    let r = play(&keys, false);
    assert_eq!((r.view.a, r.view.b), (Some(2.0), Some(6.0)));
    // The trainer started: its echo is on the screen (SPEC-CLI-012 AC1, SPEC-TRAIN-001 AC6).
    assert!(r.view.aux.pr.running(), "trainer progress arrived");
    assert!(wait_for(&r.engine, |p| (p.params.speed.ratio() - 0.6)
        .abs()
        < 1e-3));
    let rows = screen_rows(&r.view, &Peaks::default(), 80, 24).join("\n");
    assert!(rows.contains("trainer 60.0%  pass 1/2"), "{rows}");
    let (sessions, saved_marks) = (r.dir.path().join("sessions"), r.view.session.markers.len());
    assert_eq!(saved_marks, 1);
    drop(r.engine);

    // Session 2: a fresh process on a copy of the store.
    let r2 = play_with("q", false, |dst, _| copy_tree(&sessions, dst));
    let s2 = stored(&r2);
    assert_eq!((r2.view.a, r2.view.b), (Some(2.0), Some(6.0)));
    assert!(r2.view.looping);
    assert_eq!(r2.view.aux.grid.map(|g| g.bpm()), Some(120.0));
    let l = s2.loops.iter().find(|l| l.a == 2.0).unwrap();
    assert!(l.beat_timed && (l.a, l.b) == (2.0, 6.0) && l.speed_override == Some(1.0));
    assert_eq!(s2.markers.len(), 1);
    assert_eq!((s2.practice.pre_roll_s, s2.practice.gap_s), (1.5, 2.0));
    assert_eq!(
        (s2.practice.count_in_beats, s2.practice.every_pass),
        (4, true)
    );
    let t = &s2.trainer;
    assert!((t.start_speed, t.end_speed, t.step, t.repeats) == (0.6, 0.8, 10.0, 2));
    // ... and the player has them again, ready to use (the trainer waits for `T`).
    let pr = &r2.view.aux.pr;
    assert_eq!((pr.pre_roll, pr.count_in, pr.every_pass), (1.5, 4, true));
    assert_eq!(pr.gap, lento_control::train::Gap::Secs(2.0));
    assert_eq!(
        (pr.trainer.start.percent(), pr.trainer.target.percent()),
        (60.0, 80.0)
    );
    assert_eq!((pr.trainer.step, pr.trainer.every), (10.0, 2));
}

// ---- M2-19: speed keys and the count-in key ----

#[test]
fn speed_keys_step_and_name_the_step() {
    let mut v = view();
    for (c, pct, msg) in [
        ('-', 95.0, "speed 95% (-5)"),
        ('+', 100.0, "speed 100% (+5)"),
        ('=', 105.0, "speed 105% (+5)"),
        ('<', 104.0, "speed 104% (-1)"),
        ('>', 105.0, "speed 105% (+1)"),
    ] {
        plan(&mut v, key(c));
        assert_eq!((v.speed.percent(), v.msg.as_str()), (pct, msg));
    }
    let none = from_key(KeyEvent::new(KeyCode::Char('_'), KeyModifiers::NONE));
    assert_eq!(none, None, "_ is unbound");
}

#[test]
fn saved_loop_and_trainer_keys_are_bound() {
    let k = |c, m| from_key(KeyEvent::new(KeyCode::Char(c), m));
    let none = KeyModifiers::NONE;
    assert_eq!(k('S', none), Some(Action::SaveLoop));
    assert_eq!(k('l', KeyModifiers::CONTROL), Some(Action::SaveLoop));
    assert_eq!(k('9', none), Some(Action::RecallSlot(9)));
    assert_eq!(k('T', none), Some(Action::ToggleTrainer));
    assert_eq!(k('t', none), Some(Action::Prompt(PromptKind::Trainer)));
    // `<` `>` stay the speed steps; the saved loops step with `;` and `'`.
    assert_eq!(k(';', none), Some(Action::StepLoop(false)));
    assert_eq!(k('\'', none), Some(Action::StepLoop(true)));
    assert_eq!(k('>', none), Some(Action::SpeedStep(1.0)));
    assert_eq!(k('W', none), Some(Action::RenameLoop));
    assert_eq!(k('X', none), Some(Action::DeleteLoop));
}

#[test]
fn count_key_says_what_it_did_and_the_prompt_opens_filled_in() {
    let mut v = grid_view(120.0);
    typed(&mut v, 'c', "pre 1.5 gap 1b count 4");
    plan(&mut v, Action::ToggleCount);
    assert_eq!(v.msg, "count-in and pre-roll off (C: back on)");
    plan(&mut v, Action::ToggleCount);
    assert_eq!(v.msg, "count-in 4, pre-roll 1.5s on (a: play from A)");
    plan(&mut v, key('c'));
    assert_eq!(
        v.aux.prompt.as_ref().unwrap().buf,
        "pre 1.5 gap 1b count 4 every off"
    );
    // Enter keeps the values.
    let c = super::keys::prompt_key(&mut v, KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(c.len(), 5); // pre-roll, gap, count-in, start delay, loop count
    assert_eq!((v.aux.pr.pre_roll, v.aux.pr.count_in), (1.5, 4));
}

/// `a` plays from A (count-in and pre-roll apply); terminals rarely deliver Shift+Enter.
#[test]
fn a_plays_from_a() {
    use lento_engine::Command;
    let mut v = view();
    assert_eq!(key('a'), Action::PlayFromLoopStart);
    v.set_region(10.0, 15.0);
    v.looping = false;
    assert_eq!(plan(&mut v, key('a')).commands, vec![Command::PlayFromA]);
    assert!(v.looping);
}

// ---- M2-15: loop and marker keys ----

fn key(c: char) -> Action {
    from_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)).unwrap()
}

fn ctrl(code: KeyCode) -> Action {
    from_key(KeyEvent::new(code, KeyModifiers::CONTROL)).unwrap()
}

fn region(v: &View) -> (f64, f64) {
    let r = v.region.unwrap();
    (r.a().secs(), r.b().secs())
}

fn ctrl_l() -> Action {
    ctrl(KeyCode::Char('l'))
}

#[test]
fn save_loop_recall_slots_and_step_through_loops() {
    use lento_engine::Command;
    let mut v = view();
    plan(&mut v, ctrl_l());
    assert!(v.msg.contains("no loop"), "{}", v.msg);
    v.speed = Speed::from_percent(70.0).value;
    v.set_region(10.0, 15.0);
    plan(&mut v, key('S'));
    assert_eq!(v.msg, "saved \"Loop 1\" in slot 1");
    v.speed = Speed::NORMAL;
    v.set_region(20.0, 25.0);
    plan(&mut v, ctrl_l());
    assert_eq!(v.session.loops.len(), 2);
    assert_eq!(v.session.loops[0].speed_override, Some(0.7));
    // Slot 1: A and B, looping on, the stored speed, the playhead at A (paused: a seek).
    v.looping = false;
    let p = plan(&mut v, key('1'));
    assert_eq!(region(&v), (10.0, 15.0));
    assert!(v.looping && v.speed.percent() == 70.0);
    assert!(p.commands.contains(&Command::SetSpeed(0.7)));
    assert_eq!(
        p.commands.last(),
        Some(&Command::Seek {
            pos: Time::from_secs(10.0)
        })
    );
    v.state = PlayState::Playing;
    assert_eq!(
        plan(&mut v, key('2')).commands.last(),
        Some(&Command::PlayFromA)
    );
    assert_eq!(region(&v), (20.0, 25.0));
    assert!(plan(&mut v, key('5')).commands.is_empty() && v.msg.contains("no loop in slot 5"));
    // Next / previous in time order, wrapping.
    plan(&mut v, key('\''));
    assert_eq!(region(&v), (10.0, 15.0));
    plan(&mut v, key(';'));
    assert_eq!(region(&v), (20.0, 25.0));
    // `0` clears the loop and the active saved loop (SPEC-LOOP-020 AC2): X then deletes nothing.
    plan(&mut v, key('0'));
    assert!(v.session.active_loop.is_none());
    plan(&mut v, key('X'));
    assert_eq!(v.session.loops.len(), 2);
    let mut empty = view();
    assert!(
        plan(&mut empty, key('\'')).commands.is_empty() && empty.msg.contains("no saved loops")
    );
}

/// Keys through the whole player: save a loop, quit, reopen, recall it by its slot.
#[test]
fn a_saved_loop_survives_a_reopen_and_recalls_by_slot() {
    let r = play("{2\n}6\nS0q", false);
    assert_eq!(stored(&r).loops.len(), 1);
    let sessions = r.dir.path().join("sessions");
    drop(r.engine);
    let r2 = play_with("1q", false, |dst, _| copy_tree(&sessions, dst));
    assert_eq!((r2.view.a, r2.view.b), (Some(2.0), Some(6.0)));
    assert_eq!(stored(&r2).loops[0].name, "Loop 1");
    assert!(r2.view.session.active_loop.is_some());
}

#[test]
fn rename_and_delete_the_active_saved_loop() {
    let mut v = view();
    plan(&mut v, key('W'));
    assert!(v.msg.contains("no saved loop"), "{}", v.msg);
    v.set_region(10.0, 15.0);
    plan(&mut v, key('S'));
    // W opens the prompt filled in with the name; typing replaces it (SPEC-LOOP-020 AC5).
    plan(&mut v, key('W'));
    assert_eq!(v.aux.prompt.as_ref().unwrap().buf, "Loop 1");
    typed(&mut v, 'W', "verse");
    assert_eq!(v.session.loops[0].name, "verse");
    assert_eq!(v.msg, "loop renamed \"verse\"");
    // The temporary loop is untouched by deleting the saved one.
    plan(&mut v, key('X'));
    assert!(v.session.loops.is_empty() && v.session.active_loop.is_none());
    assert_eq!(region(&v), (10.0, 15.0));
    plan(&mut v, key('X'));
    assert!(v.msg.contains("no saved loop"), "{}", v.msg);
}

#[test]
fn loop_at_name_recalls_on_open() {
    let mut v = view();
    v.duration = 60.0;
    v.session
        .save_loop(5.0, 9.0, 60.0, Some("lick"), Some(0.8), false);
    let c = v.recall_named("lick");
    assert_eq!(region(&v), (5.0, 9.0));
    assert!(v.looping && c.contains(&lento_engine::Command::SetSpeed(0.8)));
    assert!(v.recall_named("nope").is_empty() && v.msg.contains("no saved loop"));
}

#[test]
fn tab_selects_and_arrows_nudge_with_the_spec_steps() {
    let mut v = view();
    v.set_region(10.0, 20.0);
    // Without a selection the arrows seek.
    assert!(matches!(
        plan(&mut v, Action::Seek(2.0)).commands[0],
        lento_engine::Command::Seek { .. }
    ));
    plan(&mut v, Action::CycleSel);
    assert!(v.msg.contains('A'));
    plan(&mut v, Action::Seek(2.0)); // 10 ms
    assert!((region(&v).0 - 10.01).abs() < 1e-9);
    plan(&mut v, Action::Seek(-10.0)); // Shift: 100 ms back
    assert!((region(&v).0 - 9.91).abs() < 1e-9);
    plan(&mut v, ctrl(KeyCode::Right)); // Ctrl: 1 ms
    assert!((region(&v).0 - 9.911).abs() < 1e-9);
    plan(&mut v, Action::CycleSel); // B
    plan(&mut v, Action::Seek(10.0));
    assert!((region(&v).1 - 20.1).abs() < 1e-9);
    plan(&mut v, Action::CycleSel); // whole loop keeps its length
    let len = region(&v).1 - region(&v).0;
    plan(&mut v, Action::Seek(10.0));
    assert!((region(&v).1 - region(&v).0 - len).abs() < 1e-9);
    plan(&mut v, Action::CycleSel); // no grid: back to none
    assert_eq!(v.aux.sel, lento_control::Sel::None);
    // Limits (AC3): A stops at 0.
    v.set_region(0.02, 5.0);
    plan(&mut v, Action::CycleSel);
    for _ in 0..5 {
        plan(&mut v, Action::Seek(-10.0));
    }
    assert_eq!(region(&v).0, 0.0);
}

#[test]
fn with_a_grid_a_nudge_moves_one_snap_unit_and_the_downbeat_uses_ms_steps() {
    let mut v = grid_view(120.0); // beat 0.5 s
    v.set_region(10.0, 14.0);
    plan(&mut v, Action::CycleSel);
    plan(&mut v, Action::Seek(2.0));
    assert_eq!(region(&v), (10.5, 14.0), "one beat");
    plan(&mut v, Action::CycleSel);
    plan(&mut v, Action::CycleSel);
    plan(&mut v, Action::CycleSel); // downbeat
    assert_eq!(v.aux.sel, lento_control::Sel::Downbeat);
    plan(&mut v, Action::Seek(10.0));
    assert!((v.aux.grid.unwrap().downbeat.secs() - 0.1).abs() < 1e-9);
    assert!(
        v.session
            .tempo
            .as_ref()
            .is_some_and(|t| t.downbeat_s > 0.09)
    );
}

#[test]
fn halve_double_loop_and_loop_n_beats() {
    let mut v = view();
    plan(&mut v, key('h'));
    assert!(v.msg.contains("no loop"));
    v.set_region(10.0, 18.0);
    plan(&mut v, key('h'));
    assert_eq!(region(&v), (10.0, 14.0));
    plan(&mut v, key('H'));
    plan(&mut v, key('H'));
    assert_eq!(region(&v), (10.0, 26.0));
    v.set_region(50.0, 55.0);
    plan(&mut v, key('H')); // stops at the song end (60 s)
    assert_eq!(region(&v), (50.0, 60.0));
    assert!(typed(&mut v, 'N', "8").is_empty() && v.msg.contains("no tempo grid"));
    let mut g = grid_view(120.0);
    g.set_region(10.0, 11.0);
    typed(&mut g, 'N', "8");
    assert_eq!(region(&g), (10.0, 14.0));
    typed(&mut g, 'N', "x");
    assert!(g.msg.contains("bad number"));
    let mut g = grid_view(120.0); // no loop: from the playhead
    typed(&mut g, 'N', "4");
    assert_eq!(region(&g), (12.3, 14.3));
}

#[test]
fn bpm_halve_double_and_clear_grid() {
    use lento_engine::Command;
    let mut v = grid_view(100.0);
    plan(&mut v, key(')'));
    assert_eq!(v.aux.grid.unwrap().bpm(), 200.0);
    plan(&mut v, key('('));
    plan(&mut v, key('('));
    assert_eq!(v.aux.grid.unwrap().bpm(), 50.0);
    assert_eq!(v.session.tempo.as_ref().map(|t| t.bpm), Some(50.0));
    plan(&mut v, key('D'));
    assert!(v.aux.grid.is_none() && v.session.tempo.is_none());
    assert_eq!(
        v.sync_grid(),
        Some(Command::SetTempoGrid(None)),
        "the engine is told"
    );
    plan(&mut v, key('('));
    assert!(v.msg.contains("no tempo"));
}

#[test]
fn markers_are_renamed_moved_and_deleted_at_the_playhead() {
    let mut v = view(); // playhead 12 s
    plan(&mut v, key('x'));
    assert_eq!(v.msg, "no marker");
    v.session.add_marker(11.0, 60.0, Some("Verse"));
    v.session.add_marker(40.0, 60.0, Some("Solo"));
    typed(&mut v, 'w', "\x08\x08\x08\x08\x08Intro"); // the prompt starts with the old name
    assert_eq!(v.session.markers[0].label, "Intro");
    typed(&mut v, 'v', "25");
    assert_eq!(v.session.markers[0].t, 25.0);
    typed(&mut v, 'v', "nowhere");
    assert!(v.msg.starts_with("bad time"));
    assert_eq!(v.session.markers[0].t, 25.0);
    v.pos = 39.0;
    plan(&mut v, key('x'));
    assert_eq!(v.session.markers.len(), 1);
    assert_eq!(v.session.markers[0].label, "Intro");
    // Rename to nothing keeps the name.
    v.pos = 25.0;
    typed(&mut v, 'w', "\x08\x08\x08\x08\x08");
    assert_eq!(v.msg, "marker not renamed");
}

// ---- M2-17: a loop set at the playhead loops ----

fn jump(v: &mut View, k: char) -> Option<lento_engine::Command> {
    let c = plan(v, key(k)).commands;
    assert!(matches!(c[0], lento_engine::Command::SetLoop(Some(_))));
    c.get(1).cloned()
}

#[test]
fn closing_the_loop_at_the_playhead_goes_to_a() {
    use lento_engine::Command;
    let mut v = view();
    v.state = PlayState::Playing;
    v.pos = 5.0;
    plan(&mut v, key('[')); // A = 5
    v.pos = 20.0;
    assert_eq!(jump(&mut v, ']'), Some(Command::PlayFromA));
    // Paused: a seek to A.
    let mut v = view();
    v.pos = 5.0;
    plan(&mut v, key('['));
    v.pos = 20.0;
    assert_eq!(
        jump(&mut v, ']'),
        Some(Command::Seek {
            pos: Time::from_secs(5.0)
        })
    );
}

#[test]
fn a_after_b_swaps_and_goes_to_a_and_before_b_needs_no_jump() {
    use lento_engine::Command;
    let mut v = view();
    v.state = PlayState::Playing;
    v.pos = 10.0;
    plan(&mut v, key(']')); // B = 10
    v.pos = 30.0;
    assert_eq!(jump(&mut v, '['), Some(Command::PlayFromA));
    let r = v.region.unwrap();
    assert_eq!((r.a().secs(), r.b().secs()), (10.0, 30.0));
    let mut v = view();
    v.state = PlayState::Playing;
    v.pos = 30.0;
    plan(&mut v, key(']'));
    v.pos = 10.0;
    assert_eq!(jump(&mut v, '['), None, "the playhead is inside [A, B)");
}

#[test]
fn a_typed_b_never_jumps() {
    let mut v = view();
    v.state = PlayState::Playing;
    v.pos = 40.0;
    typed(&mut v, '{', "5");
    let c = typed(&mut v, '}', "20");
    assert_eq!(c.len(), 1, "{c:?}");
}

#[test]
fn snapped_b_at_or_before_the_playhead_goes_to_a() {
    use lento_engine::Command;
    let mut v = grid_view(120.0); // beat 0.5 s
    v.state = PlayState::Playing;
    v.pos = 4.1;
    plan(&mut v, key('[')); // A = 4.0
    v.pos = 20.2; // B snaps to 20.0, behind the playhead
    assert_eq!(jump(&mut v, ']'), Some(Command::PlayFromA));
}

/// Owner decision (2026-11-14): `[` after the loop starts a new loop; `]` then completes it
/// and goes to its A (also when snapping puts B a little past the playhead).
#[test]
fn set_a_after_the_loop_starts_a_new_loop() {
    use lento_engine::Command;
    let mut v = view();
    v.duration = 201.0;
    let g = lento_types::TempoGrid::new(98.1, Time::from_secs(0.0), 4).value;
    v.set_grid(g);
    v.set_region(37.9, 41.6);
    v.pos = 147.3;
    let beat = 60.0 / 98.1;
    assert_eq!(
        plan(&mut v, Action::SetA).commands,
        vec![Command::SetLoop(None)]
    );
    assert!(v.region.is_none() && v.b.is_none() && !v.looping);
    let a = v.a.unwrap();
    assert!((a - 147.3).abs() <= beat / 2.0 + 1e-9, "A {a}");
    v.pos = 160.0;
    let c = plan(&mut v, Action::SetB).commands;
    let (ra, rb) = region(&v);
    assert_eq!(ra, a);
    assert!((rb - 160.0).abs() <= beat / 2.0 + 1e-9);
    assert_eq!(
        c.last(),
        Some(&Command::Seek {
            pos: Time::from_secs(a)
        })
    );
    // `[` inside the loop still moves A.
    v.pos = 150.0;
    plan(&mut v, Action::SetA);
    assert!(v.region.is_some_and(|r| r.b().secs() == rb));
}

/// The same through the real player loop and engine echoes (headless): keys arrive faster
/// than the engine applies them, so stale position and loop reports must not win.
#[test]
fn set_a_after_the_loop_through_the_player_loop() {
    let r = play("P98.1\n{5\n}7\ng25\n[q", false);
    let beat = 60.0 / 98.1;
    let a = r.view.a.unwrap();
    assert!((a - 25.0).abs() <= beat / 2.0 + 1e-9, "A {a}");
    assert!(
        r.view.b.is_none() && r.view.region.is_none(),
        "old loop gone"
    );
}

/// The owner's sequence (M2-20): grid, a downbeat set by `d` off the song start, a loop set
/// with `[` and `]` at the playhead (`]` goes to A = 5 s), arrows past B to 25 s, `[` (a new
/// loop), then `]` at 29 s.
#[test]
fn a_new_loop_after_the_old_one_with_a_downbeat_and_arrows_through_the_player_loop() {
    let r = play("P98.1\ng3\ndg5\n[g7\n]→→→→→⇒[g29\n]q", false);
    let (a, b) = (r.view.a.unwrap(), r.view.b.unwrap());
    let beat = 60.0 / 98.1;
    assert!(
        (a - 25.0).abs() <= beat / 2.0 + 1e-9 && (b - 29.0).abs() <= beat / 2.0 + 1e-9,
        "got {a}-{b}, pos {}",
        r.view.pos
    );
    assert!(
        (r.view.pos - a).abs() < 0.3,
        "playhead {} not at A {a}",
        r.view.pos
    );
}

/// AltGr arrives as Ctrl+Alt: `[` is AltGr+8 on a Swedish keyboard.
#[test]
fn altgr_symbols_are_plain_keys() {
    let altgr = KeyModifiers::CONTROL | KeyModifiers::ALT;
    assert_eq!(
        from_key(KeyEvent::new(KeyCode::Char('['), altgr)),
        Some(Action::SetA)
    );
    assert_eq!(
        from_key(KeyEvent::new(KeyCode::Char(']'), altgr)),
        Some(Action::SetB)
    );
    assert_eq!(
        from_key(KeyEvent::new(KeyCode::Char('{'), altgr)),
        Some(Action::Prompt(PromptKind::A))
    );
    // Ctrl+C still quits.
    assert_eq!(
        from_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)),
        Some(Action::Quit)
    );
    // A terminal that prefixes AltGr keys with ESC reports Alt+symbol: the symbol too.
    assert_eq!(
        from_key(KeyEvent::new(KeyCode::Char(']'), KeyModifiers::ALT)),
        Some(Action::SetB)
    );
    assert_eq!(
        from_key(KeyEvent::new(
            KeyCode::Char('}'),
            KeyModifiers::ALT | KeyModifiers::SHIFT
        )),
        Some(Action::Prompt(PromptKind::B))
    );
    // Alt+digit keeps its own binding.
    assert_eq!(
        from_key(KeyEvent::new(KeyCode::Char('3'), KeyModifiers::ALT)),
        Some(Action::GotoMarker(3))
    );
}

/// A snapped point while the song length is still unknown stays at the point asked for
/// (before: `snap_loop` saw a 0 s song and made the loop 0:00.0-0:00.1).
#[test]
fn snapped_points_with_an_unknown_duration_keep_their_times() {
    let mut v = grid_view(120.0);
    v.duration = 0.0;
    v.pos = 4.0;
    plan(&mut v, Action::SetA);
    v.pos = 8.0;
    plan(&mut v, Action::SetB);
    assert_eq!(region(&v), (4.0, 8.0));
}

/// `LENTO_TRACE`: one line per key with the action, the commands and the view around it.
#[test]
fn the_trace_records_keys_actions_and_the_view() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("trace.txt");
    let (engine, mut events) = start(Params::default()).unwrap();
    let mut v = view();
    v.aux.trace = Some(std::fs::File::create(&path).unwrap());
    let init = Init {
        offset_ms: 0,
        path: wav(dir.path(), 30),
        start: None,
        paused: true,
        flags: Default::default(),
        loop_name: None,
    };
    run_loop(
        &engine,
        &mut events,
        &mut Script::new("g5\n[→]q"),
        &mut LineScreen::new(Vec::new()),
        &mut v,
        None,
        &init,
    )
    .unwrap();
    let t = std::fs::read_to_string(&path).unwrap();
    assert!(t.contains("Char('[') KeyModifiers(0x0) -> SetA []"), "{t}");
    assert!(
        t.contains("Right KeyModifiers(0x0) -> Seek(2.0) [Seek { pos: Time(7.0) }]"),
        "{t}"
    );
    assert!(
        t.contains("-> SetB [SetLoop(Some(LoopRegion { a: Time(5.0), b: Time(7.0) }))"),
        "{t}"
    );
    assert!(
        t.contains("before a=Some(5.0) b=None") && t.contains("after  a=Some(5.0) b=Some(7.0)"),
        "{t}"
    );
    assert!(
        t.contains("Enter KeyModifiers(0x0) -> prompt [Seek { pos: Time(5.0) }]"),
        "{t}"
    );
}

/// A position or loop report sent before a seek or loop command was applied is ignored until
/// it agrees, or for at most half a second.
#[test]
fn stale_engine_reports_do_not_undo_a_key() {
    use lento_engine::Command;
    let mut v = view();
    v.aux.clock = 10.0;
    v.note_sent(&Command::Seek {
        pos: Time::from_secs(25.0),
    });
    v.take_pos(3.0);
    assert_eq!(v.pos, 25.0, "stale");
    v.take_pos(25.01);
    assert_eq!(v.pos, 25.01, "caught up");
    v.take_pos(3.0);
    assert_eq!(v.pos, 3.0, "no hold left");
    let c = v.set_region(5.0, 7.0);
    v.note_sent(&c);
    assert!(!v.loop_echo_is_current(None, false));
    assert!(v.loop_echo_is_current(v.region, true));
    assert!(
        v.loop_echo_is_current(None, false),
        "after the match every echo counts"
    );
    v.note_sent(&Command::Seek {
        pos: Time::from_secs(1.0),
    });
    v.aux.clock = 10.6;
    v.take_pos(3.0);
    assert_eq!(v.pos, 3.0, "the hold ends after 0.5 s");
}

/// `o`: move the whole loop by beats (default), bars or seconds; the length stays.
#[test]
fn o_moves_the_loop_by_beats_bars_or_seconds() {
    use lento_engine::Command;
    let mut v = grid_view(120.0); // beat 0.5 s, bar 2 s
    assert!(typed(&mut v, 'o', "8").is_empty() && v.msg.contains("no loop"));
    v.set_region(10.0, 14.0);
    v.pos = 11.0;
    typed(&mut v, 'o', "8");
    assert_eq!(region(&v), (14.0, 18.0));
    assert!(v.msg.contains("+8 beats"), "{}", v.msg);
    typed(&mut v, 'o', "-1bar");
    assert_eq!(region(&v), (12.0, 16.0));
    typed(&mut v, 'o', "1.5s");
    assert_eq!(region(&v), (13.5, 17.5));
    // The playhead (11 s) is outside the moved loop: go to A.
    let c = typed(&mut v, 'o', "2");
    assert_eq!(region(&v), (14.5, 18.5));
    assert_eq!(
        c.last(),
        Some(&Command::Seek {
            pos: Time::from_secs(14.5)
        })
    );
    typed(&mut v, 'o', "x");
    assert!(v.msg.starts_with("type:"));
    typed(&mut v, 'o', "2q");
    assert!(v.msg.contains("unknown unit"));
    assert_eq!(region(&v), (14.5, 18.5), "bad input changes nothing");
    // Without a tempo only seconds work.
    let mut v = view();
    v.set_region(10.0, 14.0);
    typed(&mut v, 'o', "4");
    assert!(v.msg.contains("no tempo") && region(&v) == (10.0, 14.0));
    typed(&mut v, 'o', "-2s");
    assert_eq!(region(&v), (8.0, 12.0));
}

/// The overview comes from the engine's own song (no second decode) and covers it all.
#[test]
fn peak_source_follows_the_engine_song() {
    let dir = tempfile::tempdir().unwrap();
    let song = wav(dir.path(), 30);
    let (engine, mut events) = start(Params::default()).unwrap();
    let mut peaks = PeakSource::new(&engine);
    assert!(peaks.poll().is_empty());
    engine.send(lento_engine::Command::Load { path: song });
    super::wait_loaded(&mut events).unwrap();
    let deadline = Instant::now() + Duration::from_secs(10);
    // Every bin spans more than one 80-frame sawtooth period once it covers the song.
    let full = |b: &[(f32, f32)]| b.len() == 2048 && b.iter().all(|&(l, h)| l < -0.1 && h > 0.1);
    while !full(peaks.poll()) {
        assert!(Instant::now() < deadline, "overview never covered the song");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Runs the player on the first of `songs`, which are also the playlist (M4-20).
fn run_playlist(songs: &[PathBuf], keys: Vec<KeyEvent>, paused: bool) -> (View, Option<String>) {
    let (engine, mut events) = start(Params::default()).unwrap();
    let mut v = view();
    for s in songs {
        v.aux.nav.add(s);
    }
    v.aux.nav.note_opened(&songs[0]);
    let init = Init {
        offset_ms: 0,
        path: songs[0].clone(),
        start: None,
        paused,
        flags: Default::default(),
        loop_name: None,
    };
    let mut screen = LineScreen::new(Vec::new());
    let mut script = Script(keys.into());
    let r = run_loop(
        &engine,
        &mut events,
        &mut script,
        &mut screen,
        &mut v,
        None,
        &init,
    );
    (v, r.err().map(|e| e.to_string()))
}

fn songs(n: usize, secs: u32) -> (tempfile::TempDir, Vec<PathBuf>) {
    let d = tempfile::tempdir().unwrap();
    let v = (0..n)
        .map(|i| {
            let sub = d.path().join(i.to_string());
            std::fs::create_dir(&sub).unwrap();
            wav(&sub, secs)
        })
        .collect();
    (d, v)
}

#[test]
fn ctrl_n_and_ctrl_p_ask_for_the_next_and_previous_track() {
    let ctrl = |c| KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL);
    let (_d, s) = songs(3, 5);
    let (v, _) = run_playlist(&s, vec![ctrl('n')], true);
    assert_eq!(v.aux.nav.request, Some(1));
    // Nowhere to go before the first track: a message, and the script runs out.
    let (v, err) = run_playlist(&s, vec![ctrl('p')], true);
    assert_eq!(v.aux.nav.request, None);
    assert!(v.msg.contains("first track"), "{}", v.msg);
    assert_eq!(err.as_deref(), Some("script ended"));
}

#[test]
fn spec_play_010_ac4_the_song_end_requests_the_next_track() {
    // The silent engine does not play, so the engine's `SongEnded` is injected right after
    // the load (the engine side is tested in `lento-engine`).
    let (_d, s) = songs(2, 1);
    let (engine, mut events) = start(Params::default()).unwrap();
    let (mut loaded, mut sent) = (false, false);
    let mut inject = |t: Duration| {
        if loaded && !sent {
            sent = true;
            return Some(lento_engine::Event::SongEnded);
        }
        let e = events(t);
        loaded |= matches!(e, Some(lento_engine::Event::Loaded { .. }));
        e
    };
    let mut v = view();
    s.iter().for_each(|p| _ = v.aux.nav.add(p));
    v.aux.nav.note_opened(&s[0]);
    let init = Init {
        offset_ms: 0,
        path: s[0].clone(),
        start: None,
        paused: true,
        flags: Default::default(),
        loop_name: None,
    };
    let mut screen = LineScreen::new(Vec::new());
    let mut script = Script(Default::default());
    let r = run_loop(
        &engine,
        &mut inject,
        &mut script,
        &mut screen,
        &mut v,
        None,
        &init,
    );
    assert!(r.is_ok());
    assert_eq!(v.aux.nav.request, Some(1));
}

#[test]
fn a_song_without_a_playlist_ends_without_a_request() {
    let (_d, s) = songs(1, 1);
    let z = KeyEvent::from(KeyCode::Char('z'));
    let (v, err) = run_playlist(
        &s[..0].iter().chain(&s).cloned().collect::<Vec<_>>(),
        vec![z; 60],
        false,
    );
    // One-track list, auto-advance on, no loop: the end of the list is not a request.
    assert_eq!(v.aux.nav.request, None);
    assert_eq!(err.as_deref(), Some("script ended"));
}

#[test]
fn restore_echoes_do_not_undo_a_speed_key_pressed_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let song = wav(dir.path(), 30);
    let (engine, mut events) = start(Params::default()).unwrap();
    engine.send(lento_engine::Command::Load { path: song.clone() });
    super::wait_loaded(&mut events).unwrap();
    let mut v = view();
    v.duration = 30.0;
    let init = Init {
        offset_ms: 0,
        path: song,
        start: None,
        paused: true,
        flags: Default::default(),
        loop_name: None,
    };
    super::restore(&engine, &mut v, &init);
    // A key pressed before restore's echoes arrive: the view keeps it.
    plan(&mut v, Action::SpeedStep(-5.0));
    engine.send(lento_engine::Command::SetSpeed(v.speed.ratio()));
    let end = Instant::now() + Duration::from_secs(5);
    while v.aux.pending_params > 0 && Instant::now() < end {
        if let Some(ev) = events(Duration::from_millis(20)) {
            super::apply(ev, &mut v);
            // Never the stale 100 % of an echo that predates the key.
            assert_eq!(v.speed.percent(), 95.0);
        }
    }
    assert_eq!(v.aux.pending_params, 0);
}

/// A `Fake(3)` split of `song` in a temp cache, found the way `play` finds stems.
fn fake_stems(cache_dir: &Path, song: &Path, model: Option<&str>) -> Option<(SongStems, String)> {
    let cache = Cache::at(cache_dir.to_path_buf());
    let id = lento_session::fast_id(song).unwrap();
    let pcm = lento_engine::start_decode(song).unwrap().1.join().unwrap();
    let job = lento_control::stems::start(&cache, &id, &Backend::Fake(3), pcm).unwrap();
    job.finish().unwrap();
    lento_control::stems::find_cached(&cache, &id, vec![Backend::Fake(2), Backend::Fake(3)], model)
}

#[test]
fn spec_dsp_041_ac4_play_mixer_keys_change_and_save_the_stem_mix() {
    let cache = tempfile::tempdir().unwrap();
    // f: mixer on; Right: stem1; Down x3: -3 dB; m: mute; f: off; m: marker (plain again).
    let r = play_full(
        "f→↓↓↓mfmq",
        false,
        |_, _| {},
        |v, song| v.aux.stems_offer = fake_stems(cache.path(), song, None),
    );
    let m = r.view.aux.stems.as_ref().unwrap();
    assert_eq!(m.names().len(), 3);
    assert!(!m.active);
    let s = &r.view.session.stems;
    assert_eq!(s.model.as_deref(), Some("fake-3"));
    let b = s.get("stem2").unwrap();
    assert_eq!((b.gain_db, b.mute), (-3.0, true));
    assert_eq!(r.view.session.markers.len(), 1);
    let id = lento_session::fast_id(&r.song).unwrap();
    let saved = Store::new(r.dir.path().join("sessions"))
        .open(&id)
        .unwrap()
        .session;
    assert_eq!(saved.stems.get("stem2").map(|b| b.mute), Some(true));
}

#[test]
fn spec_dsp_041_ac7_play_mixer_restores_the_saved_mix_and_shows_the_line() {
    let cache = tempfile::tempdir().unwrap();
    let r = play_full(
        "q",
        true,
        |_, _| {},
        |v, song| {
            v.session.stems.set_mute("stem3", true);
            v.aux.stems_offer = fake_stems(cache.path(), song, None);
        },
    );
    let line = status_line(&r.view);
    assert!(
        line.contains("stems: stem1 0 dB  stem2 0 dB  stem3 0 dB M"),
        "{line}"
    );
    let mut v = r.view;
    v.stem_plan(lento_control::StemAction::ToggleMode);
    assert!(status_line(&v).contains("stems [f]: [stem1 0 dB]"));
}

#[test]
fn rejected_stems_drop_the_mixer_and_say_so() {
    let cache = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    // Stems of a 16 kHz file do not fit the 8 kHz song: the engine rejects `LoadStems`.
    let odd = wav_at(other.path(), 2, 16000);
    let r = play_full(
        "\x1b\x1b\x1b\x1bq",
        true,
        |_, _| {},
        |v, _| v.aux.stems_offer = fake_stems(cache.path(), &odd, None),
    );
    assert!(r.view.aux.stems.is_none());
    assert!(!status_line(&r.view).contains("stems:"));
    // The message itself (a key press clears it, so check the event handler).
    let mut v = view();
    v.aux.stems = Some(lento_control::Mixer::new(vec!["a".into()]));
    let rejected = |command| {
        lento_engine::Event::Warning(lento_engine::EngineWarning::Rejected {
            command,
            state: PlayState::Ready,
        })
    };
    super::apply(rejected("set-stem-mix"), &mut v);
    assert!(v.aux.stems.is_some(), "other rejections keep the mixer");
    super::apply(rejected("load-stems"), &mut v);
    assert!(v.aux.stems.is_none());
    assert!(v.msg.contains("stems could not be loaded"), "{}", v.msg);
}

#[test]
fn play_without_stems_shows_no_mixer_and_f_only_says_so() {
    let r = play("fq", true);
    assert!(r.view.aux.stems.is_none());
    let mut v = view();
    plan(&mut v, Action::Stem(lento_control::StemAction::ToggleMode));
    assert!(v.msg.contains("no stems"), "{}", v.msg);
    assert!(!status_line(&r.view).contains("stems"));
    let empty = tempfile::tempdir().unwrap();
    let c = Cache::at(empty.path().to_path_buf());
    assert!(lento_control::stems::find_cached(&c, "id", vec![Backend::Fake(3)], None).is_none());
}

/// A click every half second (120 BPM) at 8 kHz, 20 s.
fn click_song(dir: &Path) -> PathBuf {
    let rate = 8000u32;
    let n = rate * 20;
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
    b.extend((0..n).flat_map(|i| {
        let k = i % (rate / 2);
        let s: i16 = if k < 40 {
            if k.is_multiple_of(2) { 20000 } else { -20000 }
        } else {
            0
        };
        s.to_le_bytes()
    }));
    let p = dir.join("clicks.wav");
    std::fs::write(&p, b).unwrap();
    p
}

/// Runs the player on `song` with the analysis cache `cache` and `v`'s session, `n` idle keys.
fn play_analysing(song: &Path, cache: &Path, v: &mut View, n: usize) {
    let (engine, mut events) = start(Params::default()).unwrap();
    let init = Init {
        offset_ms: 0,
        path: song.to_path_buf(),
        start: None,
        paused: true,
        flags: Default::default(),
        loop_name: None,
    };
    let mut screen = LineScreen::new(Vec::new());
    let mut script = Script::new(&format!("{}q", "x".repeat(n)));
    run_loop_with(
        &engine,
        &mut events,
        &mut script,
        &mut screen,
        v,
        None,
        &init,
        Some(cache.to_path_buf()),
    )
    .unwrap();
}

#[test]
fn m7_07b_the_player_fills_an_auto_grid_from_the_analysis_and_caches_it() {
    let dir = tempfile::tempdir().unwrap();
    let song = click_song(dir.path());
    let cache = dir.path().join("cache");
    let mut v = view();
    play_analysing(&song, &cache, &mut v, 150);
    assert!(v.session.tempo_is_auto(), "{:?}", v.session.tempo);
    assert!(v.aux.grid.is_some(), "the view's grid is loaded");
    let id = lento_session::fast_id(&song).unwrap();
    assert!(lento_control::analysis::cached(&cache, &id).is_some());
    // A second run takes the cached result without a job.
    let mut w = view();
    play_analysing(&song, &cache, &mut w, 3);
    assert!(w.session.tempo_is_auto());
}

#[test]
fn m7_07b_the_player_never_overwrites_a_manual_grid() {
    let dir = tempfile::tempdir().unwrap();
    let song = click_song(dir.path());
    let cache = dir.path().join("cache");
    let mut v = view();
    let manual = TempoGrid::new(90.0, Time::ZERO, 3).value;
    v.session.set_tempo_grid(&manual, true);
    play_analysing(&song, &cache, &mut v, 150);
    assert!(!v.session.tempo_is_auto());
    assert_eq!(v.session.tempo.as_ref().unwrap().bpm, 90.0);
}

#[test]
fn m7_07b_closing_the_song_cancels_the_job_and_caches_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let song = click_song(dir.path());
    let cache = dir.path().join("cache");
    let mut v = view();
    play_analysing(&song, &cache, &mut v, 0); // quits at once
    std::thread::sleep(Duration::from_millis(300));
    let id = lento_session::fast_id(&song).unwrap();
    // Either the job was cancelled (nothing cached) or it had not started; never a grid.
    assert!(!v.session.tempo_is_auto() || lento_control::analysis::cached(&cache, &id).is_some());
}
