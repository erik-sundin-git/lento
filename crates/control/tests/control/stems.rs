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

/// M7-03 AC1 + AC5: a fake second pass over `stem1`, end to end through the cache: cached under
/// the parent stem and model, the parent split untouched, reloaded nested, and played nested.
#[test]
fn nested_second_pass_is_cached_and_nests_under_its_parent() {
    let dir = tempfile::tempdir().unwrap();
    let cache = StemCache::at(dir.path());
    let song = split(&cache, 2, "song");
    let job = lento_control::stems::start_nested(
        &cache,
        "song",
        &Backend::Fake(2),
        &song,
        "stem1",
        &Backend::FakeNested(2),
        None,
    )
    .unwrap();
    assert_eq!(job.model(), "fake-nested-2");
    let (nested, warn) = job.finish().unwrap();
    assert!(warn.is_none(), "{warn:?}");
    let want = ["stem1", "stem1/child1", "stem1/child2", "stem2"];
    assert_eq!(nested.names(), want);
    assert!(dir.path().join("song/fake-2/stem1.flac").is_file());
    assert!(
        dir.path()
            .join("song/fake-2/stem1/fake-nested-2/child1.flac")
            .is_file()
    );
    // The parent split alone is unchanged; the facade's look-up nests the children.
    let flat = cache.load(&StemKey::new("song", "fake-2")).unwrap();
    assert_eq!(flat.len(), 2);
    let back = lento_control::stems::cached(&cache, "song", &Backend::Fake(2)).unwrap();
    assert_eq!(back.names(), want);
    let tracks = back.tracks().unwrap();
    assert_eq!(tracks.pcm().parents(), [None, Some(0), Some(0), None]);
    // No such parent stem: a readable error.
    let e = lento_control::stems::start_nested(
        &cache,
        "song",
        &Backend::Fake(2),
        &song,
        "vocals",
        &Backend::FakeNested(2),
        None,
    )
    .unwrap_err();
    assert!(e.contains("vocals"), "{e}");
}

/// M7-03 follow-up (c): a nested stem cannot be split again.
#[test]
fn start_nested_on_a_nested_stem_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let cache = StemCache::at(dir.path());
    let song = split(&cache, 2, "song");
    let (nested, _) = lento_control::stems::start_nested(
        &cache,
        "song",
        &Backend::Fake(2),
        &song,
        "stem1",
        &Backend::FakeNested(2),
        None,
    )
    .unwrap()
    .finish()
    .unwrap();
    let e = lento_control::stems::start_nested(
        &cache,
        "song",
        &Backend::Fake(2),
        &nested,
        "stem1/child1",
        &Backend::FakeNested(2),
        None,
    )
    .unwrap_err();
    assert!(
        e.contains("stem1/child1") && e.contains("second-pass"),
        "{e}"
    );
}

/// M7-03 follow-up (a): a second pass still running when its parent is split again leaves no
/// children behind; the stems come back with a cache warning.
#[test]
fn second_pass_finishing_after_the_parent_was_resplit_is_not_cached() {
    let dir = tempfile::tempdir().unwrap();
    let cache = StemCache::at(dir.path());
    let song = split(&cache, 2, "song");
    let job = lento_control::stems::start_nested(
        &cache,
        "song",
        &Backend::Fake(2),
        &song,
        "stem1",
        &Backend::FakeSlow(2, 150),
        None,
    )
    .unwrap();
    // The parent is split again while the pass runs.
    let again = start(&cache, "song", &Backend::Fake(2), pcm(20_000)).unwrap();
    again.finish().unwrap();
    let (_, warn) = job.finish().unwrap();
    assert!(warn.is_some_and(|w| w.contains("split again")));
    let key = StemKey::new("song", "fake-2");
    assert!(cache.resplits(&key).is_empty());
    assert_eq!(
        lento_control::stems::cached(&cache, "song", &Backend::Fake(2))
            .unwrap()
            .len(),
        2
    );
}

/// M7-04 AC1 + AC4: two profiles, the RoFormer one first with its CPU hint, in en and sv.
#[test]
fn lead_backing_profiles_carry_the_gpu_hint_in_both_languages() {
    use lento_control::i18n::{I18n, with_scoped};
    use lento_control::stems::lead_backing_profiles;
    for (loc, hint) in [
        (
            "en",
            "GPU recommended; about 12 min per audio-minute on CPU",
        ),
        ("sv", "GPU rekommenderas"),
    ] {
        let p = with_scoped(std::sync::Arc::new(I18n::new(loc)), lead_backing_profiles);
        assert_eq!(p.len(), 2);
        assert_eq!(
            p[0].backend,
            Backend::LeadBacking("mel_band_roformer_karaoke_aufr33_viperx_sdr_10.1956.ckpt".into())
        );
        assert!(
            p[0].hint.as_deref().is_some_and(|h| h.starts_with(hint)),
            "{p:?}"
        );
        assert_eq!(p[1].model, "UVR_MDXNET_KARA_2.onnx");
        assert!(p[1].hint.is_none());
        assert!(
            p.iter()
                .all(|x| !x.label.is_empty() && !x.label.contains("stems-profile"))
        );
    }
}
