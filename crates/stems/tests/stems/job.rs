// SPDX-License-Identifier: GPL-3.0-or-later
//! AC2: background job with progress at least once a second and cancel within 1 s.

use std::time::{Duration, Instant};

use lento_stems::{FakeSeparator, SeparationJob, StemCache, StemError, StemKey};

#[test]
fn progress_is_reported_at_least_once_a_second() {
    let dir = tempfile::tempdir().unwrap();
    let pcm = super::song(dir.path(), 8.0); // ~86 chunks
    let sep = FakeSeparator::new(4).with_chunk_delay(Duration::from_millis(25));
    let job = SeparationJob::spawn(Box::new(sep), pcm, None);
    let mut last = (0, Instant::now());
    while !job.is_finished() {
        std::thread::sleep(Duration::from_millis(50));
        let u = job.updates();
        if u != last.0 {
            last = (u, Instant::now());
        }
        assert!(
            last.1.elapsed() < Duration::from_secs(1),
            "no progress for 1 s"
        );
    }
    assert!(job.progress() > 0.99);
    let r = job.join().unwrap();
    assert_eq!(r.stems.len(), 4);
}

#[test]
fn cancel_within_one_second_writes_no_cache() {
    let dir = tempfile::tempdir().unwrap();
    let pcm = super::song(dir.path(), 8.0);
    let cache_dir = dir.path().join("cache");
    let cache = StemCache::at(&cache_dir);
    let key = StemKey::new("song1", "fake");
    let sep = FakeSeparator::new(4).with_chunk_delay(Duration::from_millis(50));
    let job = SeparationJob::spawn(Box::new(sep), pcm, Some((cache.clone(), key.clone())));
    std::thread::sleep(Duration::from_millis(200));
    let t = Instant::now();
    job.cancel();
    let r = job.join();
    assert!(t.elapsed() < Duration::from_secs(1));
    assert!(matches!(r, Err(StemError::Cancelled)));
    assert!(cache.load(&key).is_none());
    assert!(!cache_dir.exists() || std::fs::read_dir(&cache_dir).unwrap().next().is_none());
}

#[test]
fn finished_job_fills_the_cache() {
    let dir = tempfile::tempdir().unwrap();
    let pcm = super::song(dir.path(), 1.0);
    let cache = StemCache::at(dir.path().join("cache"));
    let key = StemKey::new("song1", "fake");
    let job = SeparationJob::spawn(
        Box::new(FakeSeparator::new(3)),
        pcm,
        Some((cache.clone(), key.clone())),
    );
    let r = job.join().unwrap();
    assert!(r.cache_error.is_none());
    assert_eq!(cache.load(&key).unwrap().len(), 3);
}
