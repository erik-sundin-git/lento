// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)]
//! M7-07: analysis on open (cache, cancel, auto/manual grid).

use std::time::{Duration, Instant};

use lento_analysis::ALGO_VERSION;
use lento_control::analysis::{Opened, cached, open};
use lento_control::session::new_view;
use lento_engine::Pcm;
use lento_types::{Pitch, Speed, TempoGrid, Time};

/// A click track at 120 bpm.
fn clicks(secs: usize) -> Pcm {
    let rate = 22_050usize;
    let mut s = vec![0f32; rate * secs];
    let beat = rate / 2;
    for b in (0..s.len()).step_by(beat) {
        for i in 0..200.min(s.len() - b) {
            s[b + i] = if i % 2 == 0 { 0.9 } else { -0.9 };
        }
    }
    Pcm::from_interleaved(rate as u32, 1, &s).unwrap()
}

fn wait(o: Opened) -> lento_analysis::Analysis {
    match o {
        Opened::Cached(a) => *a,
        Opened::Running(j) => {
            let t = Instant::now();
            while !j.is_finished() {
                assert!(t.elapsed() < Duration::from_secs(120));
                std::thread::sleep(Duration::from_millis(10));
            }
            assert!(j.progress() > 0.99);
            j.finish().unwrap().0
        }
    }
}

#[test]
fn second_open_uses_the_cache_and_other_algo_version_is_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let a = wait(open(Some(dir.path()), "song1", clicks(20)));
    assert!(a.tempo.is_some());
    // JSON floats may differ in the last digit; the values are the same for our purposes.
    let c = cached(dir.path(), "song1").unwrap();
    assert!((c.tempo.unwrap().bpm - a.tempo.unwrap().bpm).abs() < 1e-9);
    assert_eq!(
        (c.beats.len(), c.key, c.beats_per_bar),
        (a.beats.len(), a.key, a.beats_per_bar)
    );
    assert!(matches!(
        open(Some(dir.path()), "song1", clicks(1)),
        Opened::Cached(_)
    ));
    // A file of another algorithm version is not read.
    let f = dir
        .path()
        .join("song1")
        .join(format!("algo-{ALGO_VERSION}.json"));
    let txt = std::fs::read_to_string(&f).unwrap().replacen(
        &format!("\"algo_version\":{ALGO_VERSION}"),
        "\"algo_version\":999",
        1,
    );
    std::fs::write(&f, txt).unwrap();
    assert!(cached(dir.path(), "song1").is_none());
    assert!(matches!(
        open(Some(dir.path()), "song1", clicks(1)),
        Opened::Running(_)
    ));
}

#[test]
fn cancel_ends_the_job_and_caches_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let Opened::Running(j) = open(Some(dir.path()), "song2", clicks(60)) else {
        panic!("not cached")
    };
    j.cancel();
    assert!(j.finish().is_err());
    assert!(cached(dir.path(), "song2").is_none());
}

#[test]
fn analysis_fills_the_grid_unless_manual() {
    let a = wait(open(None, "x", clicks(20)));
    let mut v = new_view(
        lento_session::Session::default(),
        Speed::default(),
        Pitch::default(),
    );
    assert!(v.apply_analysis(&a).is_some());
    assert!(v.session.tempo_is_auto());
    let _ = lento_control::actions::plan(&mut v, lento_control::actions::Action::ToggleSnap);
    assert!(
        v.session.tempo_is_auto(),
        "toggling snap keeps an auto grid auto"
    );
    assert!(v.apply_analysis(&a).is_some(), "an auto grid is replaced");
    // The user edits the grid: it becomes manual and a new analysis leaves it alone.
    v.set_grid(TempoGrid::new(90.0, Time::ZERO, 4).value);
    assert!(!v.session.tempo_is_auto());
    assert!(v.apply_analysis(&a).is_none());
    assert_eq!(v.session.tempo.as_ref().unwrap().bpm, 90.0);
}
