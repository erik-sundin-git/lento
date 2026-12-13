// SPDX-License-Identifier: GPL-3.0-or-later
//! AC3: FLAC cache layout, round trip, missing or unreadable file means re-split.

use std::sync::atomic::AtomicBool;

use lento_stems::{FakeSeparator, StemCache, StemKey, StemSeparator, Stems};

fn split(dir: &std::path::Path, n: usize) -> Stems {
    let pcm = super::song(dir, 1.0);
    FakeSeparator::new(n)
        .separate(&pcm, &|_| {}, &AtomicBool::new(false))
        .unwrap()
}

#[test]
fn round_trip_within_one_lsb_and_layout() {
    let dir = tempfile::tempdir().unwrap();
    let stems = split(dir.path(), 3);
    let cache = StemCache::at(dir.path().join("c"));
    let key = StemKey::new("abc", "fake");
    cache.store(&key, &stems, &AtomicBool::new(false)).unwrap();
    assert!(dir.path().join("c/abc/fake/stem2.flac").is_file());
    let back = cache.load(&key).unwrap();
    assert_eq!(back.names(), stems.names());
    for (a, b) in stems.iter().zip(&back) {
        assert_eq!(a.pcm.samples.len(), b.pcm.samples.len());
        assert_eq!(
            (a.pcm.sample_rate, a.pcm.channels),
            (b.pcm.sample_rate, b.pcm.channels)
        );
        for (x, y) in a.pcm.samples.iter().zip(&b.pcm.samples) {
            assert!((x - y).abs() <= 1.0 / 32768.0 + 1e-7, "{x} vs {y}");
        }
    }
}

#[test]
fn resplit_lives_under_the_parent_stem() {
    let dir = tempfile::tempdir().unwrap();
    let stems = split(dir.path(), 2);
    let cache = StemCache::at(dir.path().join("c"));
    let key = StemKey::new("abc", "fake").resplit("stem1", "fake2");
    cache.store(&key, &stems, &AtomicBool::new(false)).unwrap();
    assert!(
        dir.path()
            .join("c/abc/fake/stem1/fake2/stem1.flac")
            .is_file()
    );
    assert!(cache.load(&key).is_some());
}

#[test]
fn missing_or_unreadable_file_gives_none() {
    let dir = tempfile::tempdir().unwrap();
    let stems = split(dir.path(), 3);
    let cache = StemCache::at(dir.path().join("c"));
    let key = StemKey::new("abc", "fake");
    assert!(cache.load(&key).is_none());
    cache.store(&key, &stems, &AtomicBool::new(false)).unwrap();
    let f = dir.path().join("c/abc/fake/stem2.flac");
    std::fs::write(&f, b"not flac").unwrap();
    assert!(cache.load(&key).is_none());
    std::fs::remove_file(&f).unwrap();
    assert!(cache.load(&key).is_none());
}

#[test]
fn no_marker_means_incomplete() {
    let dir = tempfile::tempdir().unwrap();
    let stems = split(dir.path(), 2);
    let cache = StemCache::at(dir.path().join("c"));
    let key = StemKey::new("abc", "fake");
    cache.store(&key, &stems, &AtomicBool::new(false)).unwrap();
    std::fs::remove_file(dir.path().join("c/abc/fake/.complete")).unwrap();
    assert!(cache.load(&key).is_none());
}

#[test]
fn cancelled_store_leaves_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let stems = split(dir.path(), 2);
    let cache = StemCache::at(dir.path().join("c"));
    let key = StemKey::new("abc", "fake");
    assert!(cache.store(&key, &stems, &AtomicBool::new(true)).is_err());
    assert!(!dir.path().join("c/abc/fake").exists());
}

#[test]
fn path_traversal_names_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let stems = split(dir.path(), 2);
    let cache = StemCache::at(dir.path().join("c"));
    let key = StemKey::new("../x", "fake");
    assert!(cache.store(&key, &stems, &AtomicBool::new(false)).is_err());
}

#[test]
fn models_lists_every_completed_model_dir_of_a_song() {
    let dir = tempfile::tempdir().unwrap();
    let stems = split(dir.path(), 2);
    let cache = StemCache::at(dir.path().join("c"));
    let no = AtomicBool::new(false);
    cache
        .store(&StemKey::new("abc", "zeta"), &stems, &no)
        .unwrap();
    cache
        .store(&StemKey::new("abc", "alpha"), &stems, &no)
        .unwrap();
    cache
        .store(&StemKey::new("other", "x"), &stems, &no)
        .unwrap();
    std::fs::create_dir_all(dir.path().join("c/abc/half")).unwrap();
    assert_eq!(cache.models("abc"), ["alpha", "zeta"]);
    assert!(cache.models("missing").is_empty());
}
