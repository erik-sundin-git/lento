// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)]
//! M4-23: the v1 stories S9-S17 end to end in the window, headless, on the null backend.
//! S9 markers and marker loops, S10 saved loops, S11 the trainer through its panel, S12 an EQ
//! preset, S13 a channel mode (all restored on reopen), S14 loop x4 exported to FLAC and Ogg
//! and decoded again, S15 a playlist with auto-advance, and stage mode on and off. S16 (gap and
//! count-in) is pinned in `lento-render` (`looping.rs`) and S17 (video) in `lento-decode`
//! (`trims.rs`); S19 is the terminal key trace in `apps/cli/src/play/tests.rs`. See
//! `docs/milestones/M4-ac-audit.md`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use egui::Modifiers;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable as _;
use lento_control::{Action, ExportOpts, ExportScope, Shell, Tab, plan};
use lento_engine::{ChannelMode, EQ_PRESETS, Engine, EngineConfig};
use lento_gui::App;
use lento_session::{Loop, Session, Store};

const RATE: u32 = 8000;

fn wav(dir: &Path, name: &str, secs: u32) -> PathBuf {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: RATE,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let p = dir.join(name);
    let mut w = hound::WavWriter::create(&p, spec).unwrap();
    // A different tone per name: the session key is a content hash (`fast_id`), and identical
    // files would share one session.
    let period = 40 + (name.as_bytes()[0] % 32) as u32 * 2;
    for i in 0..RATE * secs {
        w.write_sample(((i % period) as i16 - period as i16 / 2) * 100)
            .unwrap();
    }
    w.finalize().unwrap();
    p
}

fn harness(sessions: &Path, tab: Tab) -> Harness<'static, App> {
    let (engine, rx) = Engine::new(EngineConfig::default()).expect("null engine");
    let mut app = App::new(&egui::Context::default(), engine, rx, None, None);
    app.set_session_dir(Some(sessions.to_path_buf()));
    app.set_shell(Shell {
        sidebar: false,
        drawer: true,
        tab,
        trainer_strip: true,
    });
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 1600.0))
        .wgpu()
        .build_ui_state(|ui, app: &mut App| app.show(ui), app);
    h.run_steps(3);
    h
}

fn until(h: &mut Harness<'static, App>, what: &str, f: impl Fn(&App) -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    while !f(h.state()) {
        assert!(Instant::now() < end, "timed out waiting for {what}");
        h.run_steps(3);
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn open(h: &mut Harness<'static, App>, song: &Path) {
    h.state().open_file(song.to_path_buf());
    until(h, "the song", |a| a.files().ready());
    h.run_steps(3);
}

fn click(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(3);
}

fn tab(h: &mut Harness<'static, App>, tab: Tab) {
    let mut shell = h.state().shell();
    shell.tab = tab;
    h.state_mut().set_shell(shell);
    h.run_steps(3);
}

fn press(h: &mut Harness<'static, App>, m: Modifiers, k: egui::Key) {
    h.key_press_modifiers(m, k);
    h.run_steps(3);
}

fn region(h: &Harness<'static, App>) -> Option<(f64, f64)> {
    let r = h.state().view().region?;
    Some((r.a().secs(), r.b().secs()))
}

/// Adds a marker at `t` through the `AddMarker` action (what `M` plans). The null engine
/// echoes position 0 on every frame, so a real `M` press would not land at `t`; the key itself
/// is pinned in `markers.rs::m_adds_a_marker_at_the_playhead_and_marks_the_session_dirty`.
fn marker_at(h: &mut Harness<'static, App>, t: f64) {
    let v = h.state_mut().view_mut();
    v.pos = t;
    plan(v, Action::AddMarker);
    h.run_steps(3);
}

#[test]
fn s9_to_s13_markers_loops_trainer_eq_and_channel_mode_come_back_on_reopen() {
    let d = tempfile::tempdir().unwrap();
    let sessions = d.path().join("s");
    let song = wav(d.path(), "song.wav", 40);
    let mut h = harness(&sessions, Tab::Loops);
    open(&mut h, &song);

    // S9: three markers; the drawer's "Loop to next" makes a loop between the first two.
    for t in [4.0, 12.0, 20.0] {
        marker_at(&mut h, t);
    }
    let times: Vec<f64> = h
        .state()
        .view()
        .session
        .markers
        .iter()
        .map(|m| m.t)
        .collect();
    assert_eq!(times, [4.0, 12.0, 20.0]);
    let mut nodes: Vec<_> = h.get_all_by_label("Loop to next").collect();
    nodes.sort_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y));
    nodes[0].click();
    h.run_steps(3);
    assert_eq!(region(&h), Some((4.0, 12.0)));
    assert!(h.state().view().looping);

    // S10: `Ctrl+L` saves it (named after the marker at A); clearing and slot `1` bring it back.
    press(&mut h, Modifiers::CTRL, egui::Key::L);
    {
        let s = &h.state().view().session;
        assert_eq!(s.loops.len(), 1);
        assert_eq!((s.loops[0].a, s.loops[0].b), (4.0, 12.0));
    }
    press(&mut h, Modifiers::NONE, egui::Key::Num0);
    assert_eq!(region(&h), None);
    press(&mut h, Modifiers::NONE, egui::Key::Num1);
    assert_eq!(region(&h), Some((4.0, 12.0)));
    assert!(h.state().view().looping);

    // S11: the trainer starts from its panel at the start speed (60 % by default) and stops.
    tab(&mut h, Tab::Trainer);
    click(&mut h, "Start trainer");
    until(&mut h, "the trainer running", |a| {
        a.view().aux.pr.progress.is_some_and(|p| p.running)
            && (a.view().speed.percent() - 60.0).abs() < 0.05
    });
    click(&mut h, "Stop trainer");
    until(&mut h, "the trainer stopped", |a| {
        !a.view().aux.pr.running()
    });

    // S12: the "Bass boost" preset reaches the view's EQ. S13: channel mode `left`.
    tab(&mut h, Tab::Eq);
    click(&mut h, "Presets");
    click(&mut h, "Bass boost");
    assert_eq!(h.state().view().eq().bands, EQ_PRESETS[1].bands);
    click(&mut h, "left");
    assert_eq!(h.state().view().channel_mode(), ChannelMode::Left);

    // Close (the drop saves) and reopen on the same store: everything is back.
    drop(h);
    let mut h = harness(&sessions, Tab::Eq);
    open(&mut h, &song);
    until(&mut h, "the restore", |a| {
        a.view().session.markers.len() == 3 && a.view().eq().bands == EQ_PRESETS[1].bands
    });
    let v = h.state().view();
    assert_eq!(v.channel_mode(), ChannelMode::Left);
    assert_eq!(v.session.loops.len(), 1);
}

#[test]
fn s14_a_loop_times_four_exports_to_flac_and_ogg_with_the_right_length() {
    let d = tempfile::tempdir().unwrap();
    let sessions = d.path().join("s");
    let song = wav(d.path(), "a.wav", 10);
    // A stored temporary loop 2-4 s at 100 %: four passes are 8 s.
    let s = Session {
        temp_loop: Some(Loop {
            id: "temp".into(),
            a: 2.0,
            b: 4.0,
            enabled: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    let key = lento_session::fast_id(&song).unwrap();
    Store::new(sessions.clone())
        .save_for(&song, &key, &s)
        .unwrap();
    let mut h = harness(&sessions, Tab::Export);
    open(&mut h, &song);
    until(&mut h, "the loop", |a| a.view().region.is_some());
    {
        let o: &mut ExportOpts = h.state_mut().export_opts_mut();
        o.scope = ExportScope::Loop;
        o.passes = 4;
    }
    h.run_steps(3);
    for (label, ext) in [("FLAC 16-bit", "flac"), ("Ogg Vorbis", "ogg")] {
        click(&mut h, label);
        click(&mut h, "Start export");
        until(&mut h, "the export to end", |a| !a.export_running());
        let status = h.state().export_status().to_string();
        assert!(status.starts_with("Exported"), "{label}: {status}");
        let out = std::fs::read_dir(d.path())
            .unwrap()
            .map(|e| e.unwrap().path())
            .find(|p| p.extension().is_some_and(|e| e == ext))
            .unwrap_or_else(|| panic!("no .{ext} file written"));
        let pcm = lento_decode::open(&out).unwrap().decode(|_| {}).unwrap();
        assert_eq!(pcm.sample_rate(), RATE, "{label}");
        let want = 4 * 2 * i64::from(RATE);
        let got = pcm.length().unwrap() as i64;
        // SPEC-EXP-021 AC3: +-1 ms (8 frames); Vorbis adds no more than its block padding.
        assert!(
            (got - want).abs() <= 8,
            "{label}: {got} frames, want {want}"
        );
    }
}

#[test]
fn s15_a_playlist_auto_advances_and_stage_mode_toggles() {
    let d = tempfile::tempdir().unwrap();
    let sessions = d.path().join("sessions");
    let songs: Vec<_> = ["a.wav", "b.wav"]
        .iter()
        .map(|n| wav(d.path(), n, 3))
        .collect();
    let key = lento_session::fast_id(&songs[1]).unwrap();
    let mut s = Session::default();
    s.playback.speed = 0.6;
    Store::new(sessions.clone())
        .save_for(&songs[1], &key, &s)
        .unwrap();
    let mut h = harness(&sessions, Tab::Loops);
    for p in &songs {
        h.state_mut().view_mut().aux.nav.add(p);
    }
    open(&mut h, &songs[0]);
    until(&mut h, "track 1", |a| a.view().aux.nav.current == Some(0));

    // The null engine plays no audio, so the song end is fed to the playlist directly (the
    // `SongEnded` route is `control::apply`, tested in `lento-control`). Track 2 has its own
    // session: its 60 % comes back.
    h.state_mut().view_mut().aux.nav.on_song_ended();
    until(&mut h, "track 2 with its speed", |a| {
        a.view().aux.nav.current == Some(1) && (a.view().speed.ratio() - 0.6).abs() < 1e-6
    });

    // Stage mode: F11 on, Esc off.
    press(&mut h, Modifiers::NONE, egui::Key::F11);
    assert!(h.state().stage_on());
    press(&mut h, Modifiers::NONE, egui::Key::Escape);
    assert!(!h.state().stage_on());
}
