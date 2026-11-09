// SPDX-License-Identifier: GPL-3.0-or-later
//! Decode tests against ffmpeg-generated fixtures (SPEC-PLAY-001/002/003).

mod fixtures;

use std::sync::{Arc, Mutex};

use fixtures::{CLICK_FRAME, FRAMES, fixture};
use slowdown_decode::{Cursor, ErrorKind, Pcm, open};

const SUPPORTED: &[&str] = &[
    "wav16.wav",
    "wav24.wav",
    "flac.flac",
    "aiff.aiff",
    "alac.m4a",
    "mp3_cbr.mp3",
    "mp3_vbr.mp3",
    "vorbis.ogg",
];

fn decode(name: &str) -> Option<Pcm> {
    let path = fixture(name)?;
    Some(open(&path).expect(name).decode(|_| {}).expect(name))
}

fn left(pcm: &Pcm) -> Vec<f32> {
    let ch = pcm.channels() as usize;
    pcm.to_interleaved().chunks(ch).map(|f| f[0]).collect()
}

/// Lag `l` maximising the normalised correlation of `dec[at + l..]` with `reference[at..]`.
/// Positive = `dec` has extra leading frames.
fn lag(dec: &[f32], reference: &[f32], at: usize, win: usize, max: i64) -> i64 {
    let r = &reference[at..at + win];
    let mut best = (0, f64::MIN);
    for l in -max..=max {
        let s = (at as i64 + l) as usize;
        let Some(d) = dec.get(s..s + win) else {
            continue;
        };
        let (xy, yy) = r.iter().zip(d).fold((0.0, 0.0), |(xy, yy), (a, b)| {
            (xy + *a as f64 * *b as f64, yy + *b as f64 * *b as f64)
        });
        let c = xy / yy.sqrt().max(1e-12);
        if c > best.1 {
            best = (l, c);
        }
    }
    best.0
}

/// SPEC-PLAY-001 AC1 and SPEC-PLAY-002: every format decodes to the reference length, with
/// the encoder delay removed (lag 0 against the reference, so WAV and MP3 line up exactly).
#[test]
fn formats_decode_to_reference_length_and_offset() {
    let Some(reference) = decode("ref_f32.wav") else {
        return;
    };
    let reference = left(&reference);
    assert_eq!(reference.len(), FRAMES);
    for name in SUPPORTED {
        let Some(path) = fixture(name) else { return };
        let reported = open(&path).expect(name).info().frames;
        assert!(
            matches!(reported, None | Some(480_000)),
            "{name}: {reported:?}"
        );
        let Some(pcm) = decode(name) else { return };
        assert_eq!(pcm.frames_ready(), FRAMES as u64, "{name}: length");
        assert!(pcm.is_complete());
        assert_eq!((pcm.sample_rate(), pcm.channels()), (48_000, 2), "{name}");
        let l = lag(&left(&pcm), &reference, 24_000, 12_000, 1_200);
        assert_eq!(l, 0, "{name}: offset against the reference");
    }
}

/// SPEC-PLAY-002 AC1: the click is at the same frame in WAV and MP3 (±1 ms).
#[test]
fn click_lines_up_in_wav_and_mp3() {
    let Some(wav) = decode("wav16.wav") else {
        return;
    };
    let wav = left(&wav);
    for name in ["mp3_cbr.mp3", "mp3_vbr.mp3", "vorbis.ogg"] {
        let Some(pcm) = decode(name) else { return };
        let at = lag(&left(&pcm), &wav, CLICK_FRAME - 2_000, 4_000, 1_200);
        assert_eq!(at, 0, "{name}: WAV/lossy offset");
    }
}

/// SPEC-PLAY-002 AC2: seeking to 5 s gives reference frame 240,000.
#[test]
fn seek_is_sample_accurate() {
    let (Some(flac), Some(mp3), Some(reference)) = (
        decode("flac.flac"),
        decode("mp3_vbr.mp3"),
        decode("wav16.wav"),
    ) else {
        return;
    };
    let mut c = Cursor::new(flac);
    c.seek(5.0);
    let mut got = vec![0.0; 2 * 1000];
    assert_eq!(c.read(&mut got), 1000);
    let mut want = vec![0.0; 2 * 1000];
    reference.read(240_000, &mut want);
    let err = got
        .iter()
        .zip(&want)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max);
    assert!(err < 1e-4, "lossless seek mismatch {err}");

    let mut c = Cursor::new(mp3);
    c.seek(5.0);
    let mut tail = vec![0.0; 2 * 24_000];
    c.read(&mut tail);
    let tail: Vec<f32> = tail.chunks(2).map(|f| f[0]).collect();
    let mut head = vec![0.0; 240_000];
    head.extend(tail);
    assert_eq!(lag(&head, &left(&reference), 245_000, 6_000, 1_200), 0);
}

/// SPEC-PLAY-003: duration, rate, channels, codec and tags; the file name without tags.
#[test]
fn song_info() {
    let (Some(mp3), Some(flac), Some(wav)) = (
        fixture("mp3_cbr.mp3"),
        fixture("flac.flac"),
        fixture("wav16.wav"),
    ) else {
        return;
    };
    let s = open(&mp3).expect("mp3");
    let i = s.info();
    assert_eq!(
        (i.codec.as_str(), i.sample_rate, i.channels),
        ("mp3", 48_000, 2)
    );
    assert_eq!(i.title.as_deref(), Some("Mp3 Song"));
    assert_eq!(i.artist.as_deref(), Some("Someone Else"));
    assert_eq!(i.duration_secs(), Some(10.0));
    let f = open(&flac).expect("flac");
    assert_eq!(f.info().display_title(), "Flac Song");
    assert_eq!(f.info().artist.as_deref(), Some("Someone"));
    assert_eq!(f.info().frames, Some(FRAMES as u64));
    let w = open(&wav).expect("wav");
    assert_eq!(
        (w.info().title.clone(), w.info().display_title()),
        (None, "wav16.wav".into())
    );
}

/// SPEC-PLAY-001 AC4/AC5 and ADR 0002: clear errors naming the file, never a wrong decode.
#[test]
fn refusals_are_clear() {
    let Some(dir) = fixtures::dir() else { return };
    let kind = |name: &str| open(&dir.join(name)).expect_err(name).kind;
    assert!(matches!(kind("aac_lc.m4a"), ErrorKind::NotYetSupported(_)));
    assert!(matches!(
        kind("opus.opus"),
        ErrorKind::NotYetSupported(_) | ErrorKind::UnsupportedCodec(_)
    ));
    assert!(matches!(kind("vorbis.mka"), ErrorKind::NotYetSupported(_)));
    assert!(matches!(kind("short.wav"), ErrorKind::TooShort { .. }));
    if dir.join("he_aac.m4a").exists() {
        assert!(matches!(kind("he_aac.m4a"), ErrorKind::HeAac));
    }
    let e = open(&dir.join("missing.wav")).expect_err("missing");
    assert!(matches!(e.kind, ErrorKind::Io(_)));
    assert!(e.to_string().contains("missing.wav"), "{e}");
    let junk = dir.join("junk.mp3");
    std::fs::write(&junk, vec![0x55u8; 4096]).expect("write");
    assert!(open(&junk).is_err());
}

/// SPEC-PLAY-001 AC3/AC7: background decode with progress, a readable prefix, and cancel.
#[test]
fn background_decode_progress_and_cancel() {
    let Some(path) = fixture("flac.flac") else {
        return;
    };
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s2 = seen.clone();
    let job = open(&path)
        .expect("open")
        .spawn(move |p| s2.lock().expect("lock").push(p));
    let pcm = job.pcm().clone();
    let mut prefix = [0.0f32; 8];
    pcm.read(0, &mut prefix); // lock-free read while decoding (may be empty yet)
    let done = job.join().expect("decode");
    assert!(done.is_complete() && done.frames_ready() == FRAMES as u64);
    assert!(pcm.is_complete(), "the early handle sees the full song");
    let seen = seen.lock().expect("lock");
    assert!(seen.len() >= 2, "{seen:?}");
    assert!(seen.windows(2).all(|w| w[0].frames <= w[1].frames));
    assert_eq!(seen.last().and_then(|p| p.fraction()), Some(1.0));

    let job = open(&path).expect("open").spawn(|_| {});
    job.cancel();
    let r = job.join();
    assert!(r.is_ok() || matches!(r.as_ref().map_err(|e| &e.kind), Err(ErrorKind::Cancelled)));
}
