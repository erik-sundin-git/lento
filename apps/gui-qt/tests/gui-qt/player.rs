// SPDX-License-Identifier: GPL-3.0-or-later
//! Q2: the engine bridge without Qt. `Player` (the presenter behind `PlayerModel`) drives a
//! real engine on the null audio backend (wall clock, no sound card), with the worker's
//! results delivered through a channel the way `CxxQtThread::queue` delivers them in the app.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use lento_audio_out::{NullOutput, SystemClock};
use lento_engine::{AudioPlayback, Engine, EngineConfig};
use lento_gui_qt::player::{Player, Setup};
use lento_gui_qt::tick::{Changed, FrameTick, Shown};
use lento_gui_qt::worker::{Done, Job, Worker};

/// A mono 8 kHz WAV of `secs` seconds written to `dir`: a quiet 100 Hz saw with a loud
/// 25 ms click every 0.5 s (120 BPM), so the analysis finds a tempo.
pub(crate) fn wav(dir: &Path, secs: u32) -> PathBuf {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: 8000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let p = dir.join("song.wav");
    let mut w = hound::WavWriter::create(&p, spec).expect("create wav");
    for i in 0..8000 * secs {
        let gain = if i % 4000 < 200 { 700 } else { 30 };
        w.write_sample(((i % 80) as i16 - 40) * gain)
            .expect("write sample");
    }
    w.finalize().expect("finish wav");
    p
}

pub(crate) fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("lento-gui-qt-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("temp dir");
    d
}

pub(crate) struct Rig {
    pub(crate) player: Player,
    done: Receiver<Done>,
}

impl Rig {
    pub(crate) fn new(setup: Setup) -> Self {
        let clock = Arc::new(SystemClock::default());
        let pb = AudioPlayback::new(NullOutput::new(clock)).expect("null playback");
        let (engine, events) = Engine::with_playback(EngineConfig::default(), pb).expect("engine");
        let (tx, done) = mpsc::channel();
        let player = Player::new(engine, events, setup, move |d| {
            let _ = tx.send(d);
        });
        Rig { player, done }
    }

    /// Ticks at ~60 Hz (worker results applied as they arrive) until `f` holds.
    pub(crate) fn until(&mut self, what: &str, f: impl Fn(&Player) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            while let Ok(d) = self.done.try_recv() {
                self.player.done(d);
            }
            self.player.tick(Instant::now());
            if f(&self.player) {
                return;
            }
            assert!(Instant::now() < end, "timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(16));
        }
    }
}

#[test]
fn open_play_seek_and_speed_reach_the_engine() {
    let dir = temp_dir("open");
    let song = wav(&dir, 4);
    let mut r = Rig::new(Setup::default());
    r.player.open(song);
    // Opening plays at once (as in the egui window); events were drained to get here.
    r.until("playing", |p| p.shown().playing && p.shown().duration > 3.9);
    assert!(r.player.drained() > 0, "no engine events drained");
    assert_eq!(r.player.shown().state, "playing");

    let t0 = r.player.shown().position;
    r.until("position advances", |p| p.shown().position > t0 + 0.2);

    r.player.seek(2.5);
    r.until("seek", |p| p.engine().snapshot().position.secs() >= 2.5);
    assert!(r.player.shown().position >= 2.5);

    r.player.set_speed(70.0);
    r.until("speed in the engine", |p| {
        (p.engine().snapshot().params.speed.percent() - 70.0).abs() < 1e-6
    });
    assert!((r.player.shown().speed - 70.0).abs() < 1e-6);

    r.player.set_pitch(-2.0);
    r.until("pitch in the engine", |p| {
        p.engine().snapshot().params.pitch.total_cents() == -200
    });

    r.player.pause();
    r.until("paused", |p| !p.shown().playing);
    assert_eq!(r.player.shown().state, "paused");
    let _ = std::fs::remove_dir_all(dir);
}

/// Ticks for 0.8 s, longer than the view holds a sent loop against engine echoes.
fn settle(r: &mut Rig) {
    let end = Instant::now() + Duration::from_millis(800);
    r.until("settle", |_| Instant::now() >= end);
}

#[test]
fn loop_set_and_toggled_through_control() {
    let dir = temp_dir("loop");
    let song = wav(&dir, 4);
    let mut r = Rig::new(Setup::default());
    r.player.open(song);
    r.until("loaded", |p| p.shown().duration > 3.9);
    r.player.set_loop(2.0, 1.0);
    r.until("loop", |p| p.shown().loop_on);
    // Past the view's hold time the engine's echo decides: looping is still on.
    settle(&mut r);
    assert!(r.player.shown().loop_on, "the engine did not loop");
    assert_eq!(
        (r.player.shown().loop_a, r.player.shown().loop_b),
        (1.0, 2.0)
    );
    r.player.set_loop_on(false);
    r.until("loop off", |p| !p.shown().loop_on);
    // Moving an existing loop keeps looping off (SPEC-GUI-010 AC9).
    r.player.set_loop(0.5, 1.5);
    settle(&mut r);
    let s = r.player.shown();
    assert_eq!((s.loop_a, s.loop_b, s.loop_on), (0.5, 1.5, false));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_file_that_cannot_open_is_a_status_line() {
    let dir = temp_dir("bad");
    let bad = dir.join("not-audio.wav");
    std::fs::write(&bad, b"nothing here").expect("write");
    let mut r = Rig::new(Setup::default());
    r.player.open(bad);
    r.until("status", |p| p.shown().status.contains("Cannot open"));
    assert_eq!(r.player.shown().state, "empty");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn tick_reports_only_changed_fields() {
    let mut r = Rig::new(Setup::default());
    let first = r.player.tick(Instant::now());
    assert!(first.has(Changed::STATE), "the first tick shows the state");
    let again = r.player.tick(Instant::now());
    assert!(again.is_empty(), "nothing changed: {again:?}");
    r.player.set_speed(80.0);
    let c = r.player.tick(Instant::now());
    assert!(c.has(Changed::SPEED) && !c.has(Changed::POSITION), "{c:?}");

    let a = Shown::default();
    let b = Shown {
        position: 1.0,
        ..Shown::default()
    };
    assert_eq!(Changed::between(&a, &b), Changed(Changed::POSITION));
}

#[test]
fn frame_driven_while_playing_or_dragging_else_idle_timer() {
    let mut t = FrameTick::default();
    assert!(!t.frame_driven(false));
    assert!(t.frame_driven(true));
    t.dragging = true;
    assert!(t.frame_driven(false));

    let mut r = Rig::new(Setup::default());
    r.player.tick(Instant::now());
    assert!(!r.player.shown().frame_driven);
    r.player.set_dragging(true);
    assert!(r.player.tick(Instant::now()).has(Changed::FRAME_DRIVEN));
    assert!(r.player.shown().frame_driven);
}

#[test]
fn analysis_runs_on_the_worker_after_decode() {
    let dir = temp_dir("analysis");
    let song = wav(&dir, 12);
    let mut r = Rig::new(Setup {
        store: None,
        analysis_cache: Some(dir.join("cache")),
        ..Default::default()
    });
    r.player.open(song);
    r.until("loaded", |p| p.shown().duration > 11.9);
    assert!(r.player.view().aux.grid.is_none());
    // `Done::Analysed` came back through the channel and set the auto tempo grid.
    r.until("analysed grid in the view", |p| {
        p.view().aux.grid.is_some() && p.view().session.tempo_is_auto()
    });
    let _ = std::fs::remove_dir_all(dir);
}

/// A worker whose results arrive on a channel.
fn worker() -> (Worker, Receiver<Done>) {
    let (tx, rx) = mpsc::channel();
    let w = Worker::new(move |d| {
        let _ = tx.send(d);
    });
    (w, rx)
}

/// `wav(dir, secs)` decoded, and an `Analyse` job for it as song 1 (fresh cache: it runs).
fn analyse_job(dir: &Path, secs: u32) -> Job {
    let path = wav(dir, secs);
    let (_, job) = lento_engine::start_decode(&path).expect("decode");
    Job::Analyse {
        song: 1,
        path,
        pcm: job.join().expect("decoded"),
        cache: dir.join("cache"),
    }
}

fn next(rx: &Receiver<Done>) -> Done {
    rx.recv_timeout(Duration::from_secs(20)).expect("a result")
}

// The analysis job is queued before the open, so the worker has started it when the open
// runs; a 60 s song takes far longer to analyse than a probe, so the order is fixed.
#[test]
fn a_failed_open_does_not_cancel_the_running_analysis() {
    let dir = temp_dir("keep");
    let bad = dir.join("not-audio.wav");
    std::fs::write(&bad, b"nothing here").expect("write");
    let (w, rx) = worker();
    assert!(w.submit(analyse_job(&dir, 60)));
    assert!(w.submit(Job::Open {
        path: bad,
        store: None,
    }));
    assert!(matches!(next(&rx), Done::Opened { result: Err(_), .. }));
    assert!(matches!(next(&rx), Done::Analysed { song: 1, .. }));
    let _ = std::fs::remove_dir_all(dir);
}

// The engine may still fail to load the opened song, so only `StopAnalysis` (sent on the new
// song's `Loaded`) ends the old analysis.
#[test]
fn a_successful_open_does_not_cancel_the_running_analysis_either() {
    let dir = temp_dir("keep-ok");
    let other = temp_dir("keep-ok-other");
    let (w, rx) = worker();
    assert!(w.submit(analyse_job(&dir, 60)));
    assert!(w.submit(Job::Open {
        path: wav(&other, 1),
        store: None,
    }));
    assert!(matches!(next(&rx), Done::Opened { result: Ok(_), .. }));
    assert!(matches!(next(&rx), Done::Analysed { song: 1, .. }));
    let _ = std::fs::remove_dir_all(dir);
    let _ = std::fs::remove_dir_all(other);
}

#[test]
fn stop_analysis_drops_the_running_analysis() {
    let dir = temp_dir("stop");
    let (w, rx) = worker();
    assert!(w.submit(analyse_job(&dir, 60)));
    assert!(w.submit(Job::StopAnalysis));
    assert!(w.submit(Job::Call {
        what: "marker".into(),
        f: Box::new(|| Some(Done::Failed("marker".into()))),
    }));
    assert!(matches!(next(&rx), Done::Failed(m) if m == "marker"));
    // The 60 s analysis would deliver within this wait if it were still running.
    let late = rx.recv_timeout(Duration::from_secs(3));
    assert!(late.is_err(), "stopped analysis delivered {late:?}");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_analysis_of_an_unreadable_file_is_reported() {
    let dir = temp_dir("no-id");
    let (w, rx) = worker();
    let Job::Analyse {
        song, pcm, cache, ..
    } = analyse_job(&dir, 1)
    else {
        unreachable!()
    };
    assert!(w.submit(Job::Analyse {
        song,
        path: dir.join("gone.wav"),
        pcm,
        cache,
    }));
    match next(&rx) {
        Done::Failed(e) => assert!(e.starts_with("analysis failed"), "{e}"),
        d => panic!("expected Failed, got {d:?}"),
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_panicking_job_is_reported_and_the_worker_keeps_going() {
    let dir = temp_dir("panic");
    let song = wav(&dir, 1);
    let (tx, rx) = mpsc::channel();
    let w = Worker::new(move |d| {
        let _ = tx.send(d);
    });
    assert!(w.submit(Job::Call {
        what: "test job".into(),
        f: Box::new(|| panic!("boom")),
    }));
    assert!(w.submit(Job::Open {
        path: song,
        store: None,
    }));
    let wait = || rx.recv_timeout(Duration::from_secs(10)).expect("a result");
    match wait() {
        Done::Failed(e) => assert!(e.contains("test job") && e.contains("boom"), "{e}"),
        d => panic!("expected Failed, got {d:?}"),
    }
    assert!(matches!(wait(), Done::Opened { result: Ok(_), .. }));
    drop(w);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn dropping_the_worker_cancels_its_jobs() {
    let dir = temp_dir("cancel");
    let song = wav(&dir, 300);
    let (tx, rx) = mpsc::channel();
    let w = Worker::new(move |d| {
        let _ = tx.send(d);
    });
    let (engine, events) = Engine::new(EngineConfig::default()).expect("engine");
    engine.send(lento_engine::Command::Load { path: song.clone() });
    let end = Instant::now() + Duration::from_secs(20);
    while !matches!(
        events.recv_deadline(end).expect("decode"),
        lento_engine::Event::Decoded { .. }
    ) {}
    let pcm = engine.song_pcm().expect("pcm");
    let queued = w.submit(Job::Analyse {
        song: 1,
        path: song,
        pcm,
        cache: dir.join("cache"),
    });
    assert!(queued);
    std::thread::sleep(Duration::from_millis(50));
    let t = Instant::now();
    drop(w);
    assert!(
        t.elapsed() < Duration::from_secs(5),
        "drop took {:?}",
        t.elapsed()
    );
    assert!(
        rx.try_recv().is_err(),
        "a result was delivered after cancel"
    );
    let _ = std::fs::remove_dir_all(dir);
}

/// Q12: a song whose file changed since its session was saved asks "same song?"; the answer
/// picks the session (yes: the saved speed comes back, no: a fresh one).
fn relink_case(yes: bool, speed: f64) {
    use lento_control::session::{Opened, open_song};
    let dir = temp_dir(if yes { "relink-yes" } else { "relink-no" });
    let store = lento_session::Store::new(dir.join("sessions"));
    let song = wav(&dir, 1);
    let Ok(Opened::Ready(c)) = open_song(&store, &song) else {
        panic!("fresh session")
    };
    let mut s = c.session.clone();
    s.playback.speed = 0.6;
    c.save(&s).expect("save");
    wav(&dir, 2); // same path, new content
    let mut r = Rig::new(Setup {
        store: Some(store),
        analysis_cache: None,
        ..Default::default()
    });
    assert_eq!(r.player.relink_name(), None);
    r.player.open(song);
    r.until("the question", |p| p.relink_name().is_some());
    assert_eq!(r.player.relink_name().as_deref(), Some("song.wav"));
    assert!(!r.player.shown().playing, "nothing loads before the answer");
    r.player.answer_relink(yes);
    assert_eq!(r.player.relink_name(), None);
    r.until("playing", |p| p.shown().playing && p.shown().duration > 1.9);
    assert!(
        (r.player.shown().speed - speed).abs() < 1e-6,
        "{}",
        r.player.shown().speed
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn relink_yes_restores_the_saved_session() {
    relink_case(true, 60.0);
}

#[test]
fn relink_no_starts_a_fresh_session() {
    relink_case(false, 100.0);
}

// Q11: the export runs on the worker.

fn finished_export(r: &mut Rig, since: u64) {
    r.until("the export finishes", |p| {
        p.export_report().finished > since
    });
}

#[test]
fn export_runs_on_the_worker_and_writes_the_file() {
    let dir = temp_dir("export");
    let song = wav(&dir, 3);
    let mut r = Rig::new(Setup::default());
    assert!(
        r.player.start_export(&Default::default(), false).is_err(),
        "no song: refused"
    );
    r.player.open(song.clone());
    r.until("loaded", |p| p.shown().duration > 2.9);
    r.player.set_speed(80.0);
    r.until("speed", |p| (p.shown().speed - 80.0).abs() < 1e-6);
    let o = lento_gui_qt::export::opts(0, 0, 1);
    r.player.start_export(&o, false).expect("start");
    assert!(r.player.export_report().running);
    assert!(
        r.player.start_export(&o, false).is_err(),
        "a second export while one runs"
    );
    finished_export(&mut r, 0);
    let rep = r.player.export_report();
    assert!(!rep.running && rep.message.contains(".wav"), "{rep:?}");
    let out = std::fs::read_dir(&dir)
        .expect("dir")
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p != &song && p.extension().is_some_and(|e| e == "wav"))
        .expect("an exported file");
    // 3 s at 80 % speed is 3.75 s of 8 kHz audio.
    let n = hound::WavReader::open(&out).expect("wav").duration();
    assert!((n as f64 - 30_000.0).abs() < 400.0, "{n} frames");
    // The file exists now: refused until replace is set.
    assert_eq!(
        r.player.start_export(&o, false),
        Err(lento_gui_qt::export::StartError::Exists)
    );
    r.player.start_export(&o, true).expect("replace");
    finished_export(&mut r, 1);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn export_can_be_cancelled_and_leaves_no_file() {
    let dir = temp_dir("export-cancel");
    let song = wav(&dir, 60);
    let mut r = Rig::new(Setup::default());
    r.player.open(song.clone());
    r.until("loaded", |p| p.shown().duration > 59.0);
    r.player
        .start_export(&lento_gui_qt::export::opts(0, 0, 1), false)
        .expect("start");
    r.player.cancel_export();
    finished_export(&mut r, 0);
    assert!(
        r.player
            .export_report()
            .message
            .to_lowercase()
            .contains("cancel")
    );
    let wavs = std::fs::read_dir(&dir)
        .expect("dir")
        .filter_map(Result::ok)
        .filter(|e| e.path() != song)
        .count();
    assert_eq!(wavs, 0, "a partial file was left");
    let _ = std::fs::remove_dir_all(dir);
}

// Q12: the playlist the sidebar shows is the one the keys, the end of a song and a failed open
// act on (the player swaps the active list's `Nav` into its view).

fn named_wav(dir: &Path, name: &str, secs: u32) -> PathBuf {
    let p = wav(dir, secs);
    let to = dir.join(name);
    std::fs::rename(p, &to).expect("rename");
    to
}

/// A rig over a shared playlist set holding `tracks` (the first list, active).
fn list_rig(tracks: &[PathBuf]) -> (Rig, lento_gui_qt::files::Shared) {
    let set = lento_gui_qt::playlist::PlaylistSet::default();
    let shared: lento_gui_qt::files::Shared = Arc::new(std::sync::Mutex::new(set));
    {
        let mut s = shared.lock().expect("lock");
        s.create("L");
        for t in tracks {
            s.add_active(t);
        }
    }
    let r = Rig::new(Setup {
        lists: Some(shared.clone()),
        ..Default::default()
    });
    (r, shared)
}

fn current_title(set: &lento_gui_qt::files::Shared) -> String {
    let j = set.lock().expect("lock").tracks_json();
    let at = j.find("\"current\":true").unwrap_or(0);
    j[..at]
        .rsplit("\"title\":\"")
        .next()
        .unwrap_or("")
        .split('"')
        .next()
        .unwrap_or("")
        .to_owned()
}

#[test]
fn the_end_of_a_song_opens_the_next_track_and_the_list_shows_it() {
    let dir = temp_dir("q12-end");
    let a = named_wav(&dir, "a.wav", 1);
    let b = named_wav(&dir, "b.wav", 1);
    let (mut r, set) = list_rig(&[a.clone(), b.clone()]);
    let first = set.lock().expect("lock").play_track(0).expect("path");
    r.player.open(first);
    r.until("a plays", |p| {
        p.song_path().is_some_and(|s| s.ends_with("a.wav"))
    });
    assert_eq!(current_title(&set), "a.wav");
    r.until("b follows", |p| {
        p.song_path().is_some_and(|s| s.ends_with("b.wav"))
    });
    assert_eq!(current_title(&set), "b.wav");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn the_track_action_steps_through_the_sidebar_list() {
    let dir = temp_dir("q12-keys");
    let a = named_wav(&dir, "a.wav", 5);
    let b = named_wav(&dir, "b.wav", 5);
    let (mut r, set) = list_rig(&[a, b]);
    let first = set.lock().expect("lock").play_track(0).expect("path");
    r.player.open(first);
    r.until("a plays", |p| {
        p.song_path().is_some_and(|s| s.ends_with("a.wav"))
    });
    r.player.apply_action(lento_control::Action::Track(true));
    r.until("b opens", |p| {
        p.song_path().is_some_and(|s| s.ends_with("b.wav"))
    });
    assert_eq!(current_title(&set), "b.wav");
    r.player.apply_action(lento_control::Action::Track(false));
    r.until("a again", |p| {
        p.song_path().is_some_and(|s| s.ends_with("a.wav"))
    });
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_failed_open_greys_the_track() {
    let dir = temp_dir("q12-fail");
    let bad = dir.join("bad.wav");
    std::fs::write(&bad, b"not audio").expect("write");
    let (mut r, set) = list_rig(std::slice::from_ref(&bad));
    r.player.open(bad);
    r.until("the failure", |p| p.shown().status.contains("bad.wav"));
    assert!(
        set.lock()
            .expect("lock")
            .tracks_json()
            .contains("\"missing\":true")
    );
    let _ = std::fs::remove_dir_all(dir);
}

// Q24: BPM typed and tap tempo, as in the egui window (`bpm_typed_and_tap_needs_playback`).
#[test]
fn bpm_typed_sets_the_grid_and_tap_needs_playback() {
    let dir = temp_dir("q24-bpm");
    let song = wav(&dir, 4);
    let mut r = Rig::new(Setup::default());
    r.player.open(song);
    // Opening starts playback once the song is loaded: wait for it, or the pause can come
    // first and the autoplay then turns the paused tap below into a real tap.
    r.until("playing", |p| p.shown().playing && p.shown().duration > 3.9);
    r.player.pause();
    r.until("paused", |p| {
        !p.shown().playing && p.view().state != lento_engine::PlayState::Playing
    });

    r.player.set_bpm(96.0);
    assert_eq!(r.player.view().aux.grid.map(|g| g.bpm()), Some(96.0));
    r.until("bpm shown", |p| p.shown().bpm == 96.0);

    // Tap while paused: refused with the control message, the grid stays.
    r.player.tap();
    r.until("tap message", |p| {
        p.shown().status == "tap tempo while playing"
    });
    assert_eq!(r.player.shown().bpm, 96.0);

    // Not a number or not positive: refused, the grid stays.
    r.player.set_bpm(-5.0);
    assert_eq!(r.player.shown().bpm, 96.0);

    r.player.clear_bpm();
    r.until("bpm cleared", |p| p.shown().bpm == 0.0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn tap_tempo_while_playing_sets_the_bpm_after_four_taps() {
    let dir = temp_dir("q24-tap");
    let song = wav(&dir, 8);
    let mut r = Rig::new(Setup::default());
    r.player.open(song);
    r.until("playing", |p| p.shown().playing && p.shown().duration > 7.9);
    r.player.clear_bpm();
    r.until("no bpm", |p| p.shown().bpm == 0.0);
    // Taps 0.25 s apart on the wall clock: 240 BPM at speed 100 (control's timing rules).
    for _ in 0..5 {
        r.player.tap();
        let end = Instant::now() + Duration::from_millis(250);
        r.until("next tap", |_| Instant::now() >= end);
    }
    r.until("tapped bpm", |p| p.shown().bpm > 0.0);
    let bpm = r.player.shown().bpm;
    assert!((bpm - 240.0).abs() < 30.0, "{bpm}");
    let _ = std::fs::remove_dir_all(dir);
}
