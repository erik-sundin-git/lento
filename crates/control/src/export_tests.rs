// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)]
//! M4-18: SPEC-GUI-014 Export, EXP-030 AC1-AC3, EXP-031 AC1/AC2/AC4, EXP-040 AC1/AC2.

use std::time::{Duration, Instant};

use lento_session::Session;
use lento_types::{LoopRegion, Time};

use super::*;
use crate::session::new_view;

fn wav(dir: &Path, name: &str, secs: u32) -> PathBuf {
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 8000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let p = dir.join(name);
    let mut w = hound::WavWriter::create(&p, spec).unwrap();
    for i in 0..8000 * secs {
        let s = ((i % 80) as i16 - 40) * 100;
        w.write_sample(s).unwrap();
        w.write_sample(s).unwrap();
    }
    w.finalize().unwrap();
    p
}

fn view() -> View {
    new_view(
        Session::default(),
        Speed::from_percent(75.0).value,
        Pitch::default(),
    )
}

fn request(song: PathBuf, out: PathBuf) -> Request {
    Request {
        song,
        out,
        settings: Settings::default(),
        format: Format::Wav16,
        overwrite: false,
    }
}

fn finish(r: &mut Running) -> Vec<Update> {
    let end = Instant::now() + Duration::from_secs(60);
    let mut all = Vec::new();
    while !r.finished() {
        assert!(Instant::now() < end, "export did not finish");
        all.extend(r.poll());
        std::thread::sleep(Duration::from_millis(10));
    }
    all
}

#[test]
fn settings_follow_the_view_and_the_scope() {
    let mut v = view();
    let mut o = Opts::default();
    let s = o.settings(&v).unwrap();
    assert!((s.speed.percent() - 75.0).abs() < 1e-9 && s.range.is_none());
    o.scope = Scope::Loop;
    assert!(o.settings(&v).is_err(), "a loop export needs a loop");
    let r = LoopRegion::new(
        Time::from_secs(1.0),
        Time::from_secs(3.0),
        Time::from_secs(10.0),
    );
    v.region = Some(r.value);
    o.passes = 3;
    o.fade_out = 2.0;
    o.normalize = true;
    let s = o.settings(&v).unwrap();
    assert_eq!(s.loop_export.unwrap().passes, 3);
    assert_eq!(
        (s.effects.fade_out_secs, s.effects.normalize_dbfs),
        (2.0, Some(-1.0))
    );
    o.scope = Scope::Range;
    assert!(o.settings(&v).unwrap().range.is_some());
}

#[test]
fn names_come_from_the_template_and_the_title_shows_the_suffix() {
    let v = view();
    let o = Opts {
        fmt: Fmt::Flac16,
        ..Opts::default()
    };
    let s = o.settings(&v).unwrap();
    let t = o.target(&s, Path::new("/m/song.mp3")).unwrap();
    assert_eq!(t, Path::new("/m/song-75.flac"));
    let o = Opts {
        dir: Some("/out".into()),
        template: "{stem}_{n}.{ext}".into(),
        ..o
    };
    let t = o.target(&s, Path::new("/m/song.mp3")).unwrap();
    assert_eq!(t, Path::new("/out/song_1.flac"));
    let bad = Opts {
        template: "{bogus}".into(),
        ..o
    };
    assert!(bad.file_name(&s, Path::new("a.wav")).is_err());
    let p = Pitch::from_cents(-185).value;
    let t = title_preview("Riff", Speed::from_percent(75.0).value, p);
    assert!(t.starts_with("Riff (75.0%") && t.contains("st"), "{t}");
    assert_eq!(
        title_preview("Riff", Speed::NORMAL, Pitch::default()),
        "Riff"
    );
}

#[test]
fn every_format_exports_in_the_background() {
    let d = tempfile::tempdir().unwrap();
    let song = wav(d.path(), "a.wav", 3);
    for (i, fmt) in Fmt::ALL.into_iter().filter(|f| *f != Fmt::Mp3).enumerate() {
        let dir = d.path().join(format!("o{i}"));
        std::fs::create_dir(&dir).unwrap();
        let o = Opts {
            fmt,
            dir: Some(dir),
            ..Opts::default()
        };
        let s = o.settings(&view()).unwrap();
        let out = o.target(&s, &song).unwrap();
        let mut req = request(song.clone(), out.clone());
        (req.settings, req.format) = (s, o.format());
        let mut r = Running::start(req);
        let ups = finish(&mut r);
        assert_eq!(ups.last(), Some(&Update::Done(out.clone())), "{fmt:?}");
        assert!(out.metadata().unwrap().len() > 100, "{fmt:?}");
    }
}

#[test]
fn an_existing_file_needs_a_confirmation_and_is_kept_without_it() {
    let d = tempfile::tempdir().unwrap();
    let song = wav(d.path(), "a.wav", 1);
    let out = d.path().join("o.wav");
    std::fs::write(&out, b"keep").unwrap();
    let mut req = request(song, out.clone());
    assert!(req.needs_confirm());
    let mut r = Running::start(req.clone());
    assert!(matches!(finish(&mut r).last(), Some(Update::Failed(_))));
    assert_eq!(std::fs::read(&out).unwrap(), b"keep");
    req.overwrite = true;
    assert!(!req.needs_confirm());
    let mut r = Running::start(req);
    assert!(matches!(finish(&mut r).last(), Some(Update::Done(_))));
    assert!(std::fs::read(&out).unwrap().len() > 100);
}

#[test]
fn cancel_stops_within_a_second_and_leaves_no_file() {
    let d = tempfile::tempdir().unwrap();
    let song = wav(d.path(), "long.wav", 600);
    let out = d.path().join("o.wav");
    let mut r = Running::start(request(song, out));
    // Wait for rendering to start (a progress report), then cancel.
    let end = Instant::now() + Duration::from_secs(30);
    let mut seen = false;
    while !seen {
        assert!(Instant::now() < end);
        seen = r.poll().iter().any(|u| matches!(u, Update::Progress(_)));
        std::thread::sleep(Duration::from_millis(5));
    }
    let t = Instant::now();
    r.cancel();
    let ups = finish(&mut r);
    assert!(t.elapsed() < Duration::from_secs(1), "{:?}", t.elapsed());
    assert_eq!(ups.last(), Some(&Update::Cancelled));
    let n = std::fs::read_dir(d.path()).unwrap().count();
    assert_eq!(n, 1, "no output or .part left");
}

#[test]
fn progress_comes_at_least_once_a_second() {
    let d = tempfile::tempdir().unwrap();
    let song = wav(d.path(), "long.wav", 300);
    let mut r = Running::start(request(song, d.path().join("o.wav")));
    let mut stamps = Vec::new();
    let end = Instant::now() + Duration::from_secs(60);
    while !r.finished() {
        assert!(Instant::now() < end);
        if r.poll().iter().any(|u| matches!(u, Update::Progress(_))) {
            stamps.push(Instant::now());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let worst = stamps
        .windows(2)
        .map(|w| w[1] - w[0])
        .max()
        .unwrap_or_default();
    assert!(worst < Duration::from_secs(1), "gap {worst:?}");
}

#[test]
fn a_failing_file_does_not_stop_the_batch() {
    let d = tempfile::tempdir().unwrap();
    let a = wav(d.path(), "a.wav", 1);
    let bad = d.path().join("bad.wav");
    std::fs::write(&bad, b"not audio").unwrap();
    let c = wav(d.path(), "c.wav", 1);
    let out = d.path().join("out");
    std::fs::create_dir(&out).unwrap();
    let inputs = [a, bad, c];
    let o = Opts::default();
    let job = BatchJob {
        inputs: &inputs,
        dir: &out,
        opts: &o,
        settings: Settings::default(),
        jobs: 2,
        overwrite: false,
    };
    let count = AtomicUsize::new(0);
    let res = batch(&job, &AtomicBool::new(false), &|_, _| {
        count.fetch_add(1, Ordering::Relaxed);
    });
    assert_eq!(count.load(Ordering::Relaxed), 3);
    assert!(matches!(res[0], BatchResult::Done(_)), "{res:?}");
    assert!(matches!(res[2], BatchResult::Done(_)), "{res:?}");
    assert!(matches!(res[1], BatchResult::Failed(_)), "{res:?}");
    assert!(out.join("a-100.wav").exists() && out.join("c-100.wav").exists());
    // Cancelled before it starts: nothing runs.
    let res = batch(&job, &AtomicBool::new(true), &|_, _| {});
    assert!(res.iter().all(|r| *r == BatchResult::Cancelled));
}
