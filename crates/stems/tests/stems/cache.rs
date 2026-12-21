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

/// M7-03 AC1 + AC5: a fake second pass over the cached `stem1` is stored under the parent stem
/// and model, leaves the parent split intact, and loads back nested as `stem1/child1..`.
#[test]
fn nested_resplit_round_trips_without_clobbering_the_parent() {
    let dir = tempfile::tempdir().unwrap();
    let cache = StemCache::at(dir.path().join("c"));
    let no = AtomicBool::new(false);
    let key = StemKey::new("abc", "fake");
    cache.store(&key, &split(dir.path(), 2), &no).unwrap();
    let parent = cache.load(&key).unwrap();
    let pcm = parent.get("stem1").unwrap().pcm.to_pcm().unwrap();
    let mut sep = FakeSeparator::nested(2);
    let kids = sep.separate(&pcm, &|_| {}, &no).unwrap();
    let child_key = key.resplit("stem1", sep.model_id());
    cache.store(&child_key, &kids, &no).unwrap();

    assert!(dir.path().join("c/abc/fake/stem1.flac").is_file());
    assert!(
        dir.path()
            .join("c/abc/fake/stem1/fake-nested/child2.flac")
            .is_file()
    );
    assert_eq!(cache.load(&key).unwrap().names(), parent.names());
    assert_eq!(
        cache.resplits(&key),
        [("stem1".into(), "fake-nested".into())]
    );
    let nested = cache.load_nested(&key).unwrap();
    let names: Vec<String> = nested.names().iter().map(|n| n.to_string()).collect();
    assert_eq!(names, ["stem1", "stem1/child1", "stem1/child2", "stem2"]);
    // The children sum to the parent (both round-tripped through 16-bit FLAC).
    let p = &nested.get("stem1").unwrap().pcm.samples;
    let (a, b) = (
        &nested.get("stem1/child1").unwrap().pcm.samples,
        &nested.get("stem1/child2").unwrap().pcm.samples,
    );
    for i in 0..p.len() {
        assert!((a[i] + b[i] - p[i]).abs() <= 2.0 / 32768.0, "frame {i}");
    }
}

/// ADR 0011 §2: re-splitting or deleting the parent drops its children.
#[test]
fn storing_or_removing_the_parent_invalidates_its_resplits() {
    let dir = tempfile::tempdir().unwrap();
    let cache = StemCache::at(dir.path().join("c"));
    let no = AtomicBool::new(false);
    let key = StemKey::new("abc", "fake");
    let stems = split(dir.path(), 2);
    cache.store(&key, &stems, &no).unwrap();
    cache
        .store(&key.resplit("stem1", "m2"), &stems, &no)
        .unwrap();
    assert_eq!(cache.load_nested(&key).unwrap().len(), 4);
    cache.store(&key, &stems, &no).unwrap();
    assert!(cache.resplits(&key).is_empty());
    assert_eq!(cache.load_nested(&key).unwrap().len(), 2);
    cache
        .store(&key.resplit("stem1", "m2"), &stems, &no)
        .unwrap();
    cache.remove(&key).unwrap();
    assert!(cache.load_nested(&key).is_none());
    assert!(cache.load(&key.resplit("stem1", "m2")).is_none());
    cache.remove(&key).unwrap();
}

/// A re-split whose audio does not match the parent (another length) is skipped.
#[test]
fn mismatched_resplit_is_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let cache = StemCache::at(dir.path().join("c"));
    let no = AtomicBool::new(false);
    let key = StemKey::new("abc", "fake");
    cache.store(&key, &split(dir.path(), 2), &no).unwrap();
    let other = tempfile::tempdir().unwrap();
    let short = FakeSeparator::new(2)
        .separate(&super::song(other.path(), 0.5), &|_| {}, &no)
        .unwrap();
    cache
        .store(&key.resplit("stem2", "m"), &short, &no)
        .unwrap();
    assert_eq!(cache.load_nested(&key).unwrap().len(), 2);
}

/// M7-03 follow-up (a): a second pass is stored only while its parent split is unchanged.
#[test]
fn store_resplit_refuses_when_the_parent_was_stored_again() {
    let dir = tempfile::tempdir().unwrap();
    let cache = StemCache::at(dir.path().join("c"));
    let no = AtomicBool::new(false);
    let key = StemKey::new("abc", "fake");
    let stems = split(dir.path(), 2);
    cache.store(&key, &stems, &no).unwrap();
    let stamp = cache.stamp(&key);
    assert!(stamp.is_some());
    // Unchanged parent: stored.
    let child = key.resplit("stem1", "m1");
    cache
        .store_resplit(&child, stamp.as_deref(), &stems, &no)
        .unwrap();
    assert_eq!(cache.resplits(&key).len(), 1);
    // The parent is split again (children dropped); the late result is not stored.
    cache.store(&key, &stems, &no).unwrap();
    assert!(cache.resplits(&key).is_empty());
    let e = cache
        .store_resplit(&key.resplit("stem1", "m2"), stamp.as_deref(), &stems, &no)
        .unwrap_err();
    assert!(e.to_string().contains("split again"), "{e}");
    assert!(cache.resplits(&key).is_empty());
    // The parent removed: also refused.
    let stamp = cache.stamp(&key);
    cache.remove(&key).unwrap();
    assert!(
        cache
            .store_resplit(&key.resplit("stem1", "m2"), stamp.as_deref(), &stems, &no)
            .is_err()
    );
    assert!(!dir.path().join("c/abc").join("fake").exists());
}

fn set_marker_age(cache: &StemCache, key: &StemKey, age: std::time::Duration) {
    let marker = cache.dir(key).unwrap().join(".complete");
    let f = std::fs::File::options().write(true).open(marker).unwrap();
    f.set_modified(std::time::SystemTime::now() - age).unwrap();
}

/// M7-03 follow-up (b): the newest second pass wins, not the first model by name.
#[test]
fn load_nested_prefers_the_newest_second_pass() {
    let dir = tempfile::tempdir().unwrap();
    let cache = StemCache::at(dir.path().join("c"));
    let no = AtomicBool::new(false);
    let key = StemKey::new("abc", "fake");
    cache.store(&key, &split(dir.path(), 2), &no).unwrap();
    let pcm = cache
        .load(&key)
        .unwrap()
        .get("stem1")
        .unwrap()
        .pcm
        .to_pcm()
        .unwrap();
    let two = FakeSeparator::nested(2)
        .separate(&pcm, &|_| {}, &no)
        .unwrap();
    let three = FakeSeparator::nested(3)
        .separate(&pcm, &|_| {}, &no)
        .unwrap();
    let (a, z) = (
        key.resplit("stem1", "a-model"),
        key.resplit("stem1", "z-model"),
    );
    cache.store(&a, &two, &no).unwrap();
    cache.store(&z, &three, &no).unwrap();
    let hour = std::time::Duration::from_secs(3600);
    let count = |c: &StemCache| c.load_nested(&key).unwrap().len();
    // z stored later: its three children win although `a-model` sorts first.
    set_marker_age(&cache, &a, hour);
    set_marker_age(&cache, &z, std::time::Duration::ZERO);
    assert_eq!(count(&cache), 2 + 3);
    // Now a is the newer one.
    set_marker_age(&cache, &a, std::time::Duration::ZERO);
    set_marker_age(&cache, &z, hour);
    assert_eq!(count(&cache), 2 + 2);
}
