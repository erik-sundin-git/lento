// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)]
//! M5-08a: the stem-split facade (SPEC-DSP-041 AC1-AC3) with `FakeSeparator`.

use std::time::{Duration, Instant};

use lento_control::stems::{
    Backend, ModelDownload, Models, Opened, SongStems, error_text, model_path, open, start,
};
use lento_engine::Pcm;
use lento_stems::{StemCache, StemError, StemKey};

fn pcm(frames: usize) -> Pcm {
    let s: Vec<f32> = (0..frames * 2)
        .map(|i| ((i % 200) as f32 - 100.0) / 128.0)
        .collect();
    Pcm::from_interleaved(44_100, 2, &s).unwrap()
}

fn split(cache: &StemCache, n: usize, id: &str) -> SongStems {
    match open(cache, id, &Backend::Fake(n), pcm(20_000)).unwrap() {
        Opened::Splitting(s) => s.finish().unwrap().0,
        Opened::Cached(_) => panic!("unexpected cache hit"),
    }
}

#[test]
fn stem_count_follows_the_model_not_four() {
    let dir = tempfile::tempdir().unwrap();
    let cache = StemCache::at(dir.path());
    for n in [3, 5] {
        let s = split(&cache, n, "song");
        assert_eq!(s.len(), n);
        assert_eq!(s.names().len(), n);
        assert_eq!(s.tracks().unwrap().len(), n);
        assert_eq!(s.rate_channels(), (44_100, 2));
    }
}

#[test]
fn reopening_a_split_song_loads_the_cache_without_splitting() {
    let dir = tempfile::tempdir().unwrap();
    let cache = StemCache::at(dir.path());
    let first = split(&cache, 3, "song");
    match open(&cache, "song", &Backend::Fake(3), pcm(20_000)).unwrap() {
        Opened::Cached(s) => assert_eq!(s.names(), first.names()),
        Opened::Splitting(_) => panic!("re-split"),
    }
    // Another stem count is another model: not a hit.
    assert!(matches!(
        open(&cache, "song", &Backend::Fake(5), pcm(20_000)).unwrap(),
        Opened::Splitting(_)
    ));
}

#[test]
fn cancel_is_quick_and_leaves_no_cache() {
    let dir = tempfile::tempdir().unwrap();
    let cache = StemCache::at(dir.path());
    let job = start(&cache, "slow", &Backend::Fake(4), pcm(44_100 * 600)).unwrap();
    let t = Instant::now();
    job.cancel();
    let err = job.finish().unwrap_err();
    assert!(t.elapsed() < Duration::from_secs(1));
    assert_eq!(err, "Stem splitting was cancelled.");
    assert!(cache.load(&StemKey::new("slow", "fake-4")).is_none());
    let leftovers = std::fs::read_dir(dir.path().join("slow"))
        .map(|d| d.count())
        .unwrap_or(0);
    assert_eq!(leftovers, 0);
}

#[test]
fn unavailable_backends_give_readable_errors() {
    // The built-in backend's errors are unit-tested in `src/stems.rs` (they depend on the
    // user's model store, which an integration test must not read).
    let dir = tempfile::tempdir().unwrap();
    let cache = StemCache::at(dir.path());
    let b = Backend::Builtin("no-such-model".into());
    let e = open(&cache, "x", &b, pcm(10_000)).unwrap_err();
    assert!(e.contains("no stem model"), "{e}");
    let e = error_text(&StemError::Model(
        "`demucs` was not found on PATH; install it".into(),
    ));
    assert!(
        e.contains("external tool") && e.contains("not found on PATH"),
        "{e}"
    );
}

#[test]
fn model_download_is_reachable_without_network() {
    let dir = tempfile::tempdir().unwrap();
    let store = Models::at(dir.path());
    // An unknown id fails before any request is made.
    let e = ModelDownload::start(store.clone(), "no-such-model")
        .unwrap()
        .finish()
        .unwrap_err();
    assert!(e.contains("no-such-model"), "{e}");
    assert!(model_path(&store, "htdemucs").is_none());
}

#[test]
fn a_damaged_cache_is_split_again() {
    let dir = tempfile::tempdir().unwrap();
    let cache = StemCache::at(dir.path());
    split(&cache, 3, "song");
    let stem_dir = cache
        .dir(&StemKey::new("song", &Backend::Fake(3).cache_model()))
        .unwrap();
    // Truncate one stem file: unreadable, so the song is split again.
    let flac = std::fs::read_dir(&stem_dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|x| x == "flac"))
        .unwrap();
    std::fs::write(&flac, b"fLaC").unwrap();
    match open(&cache, "song", &Backend::Fake(3), pcm(20_000)).unwrap() {
        Opened::Splitting(s) => assert_eq!(s.finish().unwrap().0.len(), 3),
        Opened::Cached(_) => panic!("damaged cache was used"),
    }
}

#[test]
fn model_names_with_path_separators_still_cache() {
    for b in [
        Backend::AudioSeparator("UVR/foo.ckpt".into()),
        Backend::Demucs("..\\x".into()),
        Backend::Builtin("fake-3".into()),
    ] {
        let m = b.cache_model();
        assert!(
            !m.contains('/') && !m.contains('\\') && !m.starts_with('.'),
            "{m}"
        );
    }
    assert_ne!(
        Backend::Builtin("fake-3".into()).cache_model(),
        Backend::Fake(3).cache_model()
    );
}
