// SPDX-License-Identifier: GPL-3.0-or-later
//! Decode tests against the generated testkit fixtures (SPEC-PLAY-001/002/003).

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use slowdown_decode::{CHUNK_FRAMES, Cursor, ErrorKind, Pcm, StopReason, open};
use slowdown_testkit::fixture;
use slowdown_testkit::fixtures::FRAMES;

/// The click in the reference's left channel (1.000 s).
const CLICK_FRAME: usize = 48_000;

const SUPPORTED: &[&str] = &[
    "wav16", "wav24", "flac", "aiff", "alac", "mp3_cbr", "mp3_vbr", "vorbis",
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

fn scratch(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("decode-tests");
    std::fs::create_dir_all(&dir).expect("scratch dir");
    dir.join(name)
}

/// SPEC-PLAY-001 AC1 and SPEC-PLAY-002: every format decodes to the reference length, with
/// the encoder delay removed (lag 0 against the reference, so WAV and MP3 line up exactly).
#[test]
fn formats_decode_to_reference_length_and_offset() {
    let Some(reference) = decode("ref") else {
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

/// SPEC-PLAY-002 AC1: the click is at the same frame in WAV and the lossy formats.
#[test]
fn click_lines_up_in_wav_and_lossy_formats() {
    let Some(wav) = decode("wav16") else { return };
    let wav = left(&wav);
    for name in ["mp3_cbr", "mp3_vbr", "vorbis"] {
        let Some(pcm) = decode(name) else { return };
        let at = lag(&left(&pcm), &wav, CLICK_FRAME - 2_000, 4_000, 1_200);
        assert_eq!(at, 0, "{name}: WAV/lossy offset");
    }
}

/// Review #11: MP3 without a LAME/Xing tag loses exactly the 529-frame decoder delay.
/// Reference: ffmpeg's decode of the same file, which trims nothing here (it is 1105 frames
/// late: 529 decoder + 576 LAME encoder delay). Ours must equal it minus its first 529
/// frames, sample for sample; only the encoder delay, unknowable without the tag, remains.
#[test]
fn mp3_without_xing_drops_the_decoder_delay() {
    let (Some(ours), Some(ffmpeg), Some(reference)) = (
        decode("mp3_noxing"),
        decode("mp3_noxing_ffdec"),
        decode("ref"),
    ) else {
        return;
    };
    assert_eq!(ours.frames_ready() + 529, ffmpeg.frames_ready(), "length");
    let (a, b) = (left(&ours), left(&ffmpeg));
    let err = a
        .iter()
        .zip(&b[529..])
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f32::max);
    assert!(err < 1e-4, "ours vs ffmpeg shifted by 529: mismatch {err}");
    let encoder_delay = lag(&a, &left(&reference), 24_000, 12_000, 2_000);
    assert_eq!(encoder_delay, 576, "only LAME's encoder delay remains");
}

/// Review #11 (rule 4): a damaged packet is replaced by silence of its length, so the rest
/// of the song keeps its timestamps.
#[test]
fn damaged_packet_becomes_silence_and_keeps_timing() {
    let Some(reference) = decode("ref") else {
        return;
    };
    let reference = left(&reference);
    // FLAC: the reader skips the damaged frame, a timestamp gap that must become silence.
    // MP3: the decoder plays through the damage; length and timing must still hold.
    for (name, file, silent) in [
        ("flac", "damaged.flac", true),
        ("mp3_cbr", "damaged.mp3", false),
    ] {
        let Some(src) = fixture(name) else { return };
        let mut bytes = std::fs::read(&src).expect("read");
        let mid = bytes.len() / 2;
        bytes[mid..mid + 256].fill(0x55);
        let damaged = scratch(file);
        std::fs::write(&damaged, &bytes).expect("write");
        let pcm = open(&damaged)
            .expect("open")
            .decode(|_| {})
            .expect("decode");
        assert_eq!(pcm.frames_ready(), FRAMES as u64, "{name}: length kept");
        let l = left(&pcm);
        let zeros = l.windows(1024).any(|w| w.iter().all(|&s| s == 0.0));
        assert!(zeros || !silent, "{name}: the damaged packet is silent");
        let after = lag(&l, &reference, 432_000, 12_000, 1_200);
        assert_eq!(after, 0, "{name}: timing after it");
    }
}

/// SPEC-PLAY-002 AC2: seeking to 5 s gives reference frame 240,000.
#[test]
fn seek_is_sample_accurate() {
    let (Some(flac), Some(mp3), Some(reference)) =
        (decode("flac"), decode("mp3_vbr"), decode("wav16"))
    else {
        return;
    };
    let mut c = Cursor::new(flac);
    c.seek(5.0);
    let mut got = vec![0.0; 2 * 1000];
    c.read(&mut got);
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
        fixture("mp3_tagged"),
        fixture("flac_tagged"),
        fixture("wav16"),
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
    let name = wav.file_name().map(|n| n.to_string_lossy().into_owned());
    assert_eq!(w.info().title, None);
    assert_eq!(Some(w.info().display_title()), name);
}

/// SPEC-PLAY-001 AC4/AC5 and ADR 0002: clear errors naming the file, never a wrong decode.
#[test]
fn refusals_are_clear() {
    let kind = |name: &str| fixture(name).map(|p| open(&p).expect_err(name).kind);
    let Some(aac) = kind("aac_lc") else { return };
    assert!(matches!(aac, ErrorKind::NotYetSupported(_)));
    assert!(matches!(
        kind("opus"),
        Some(ErrorKind::NotYetSupported(_) | ErrorKind::UnsupportedCodec(_))
    ));
    assert!(matches!(
        kind("vorbis_mka"),
        Some(ErrorKind::NotYetSupported(_))
    ));
    assert!(matches!(
        kind("short_wav"),
        Some(ErrorKind::TooShort { .. })
    ));
    if let Some(he) = kind("he_aac") {
        assert!(matches!(he, ErrorKind::HeAac), "{he:?}");
    }
    let e = open(&scratch("missing.wav")).expect_err("missing");
    assert!(matches!(e.kind, ErrorKind::Io(_)));
    assert!(e.to_string().contains("missing.wav"), "{e}");
    let junk = scratch("junk.mp3");
    std::fs::write(&junk, vec![0x55u8; 4096]).expect("write");
    assert!(open(&junk).is_err());
}

/// A spawned decode whose progress callback blocks at the first report until released.
/// Returns the job, the first progress report and the release handle.
fn blocked_job(name: &str) -> Option<(slowdown_decode::DecodeJob, mpsc::Sender<()>)> {
    let path = fixture(name)?;
    let (started_tx, started_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel::<()>();
    let mut first = true;
    let job = open(&path).expect("open").spawn(move |p| {
        if std::mem::take(&mut first) {
            let _ = started_tx.send(p);
            let _ = release_rx.recv_timeout(Duration::from_secs(10));
        }
    });
    started_rx
        .recv_timeout(Duration::from_secs(10))
        .expect("first progress report");
    Some((job, release_tx))
}

/// SPEC-PLAY-001 AC3: the decoded prefix is readable while decoding is still running.
#[test]
fn prefix_is_readable_while_decoding() {
    let (Some((job, release)), Some(full)) = (blocked_job("flac"), decode("flac")) else {
        return;
    };
    let pcm = job.pcm().clone();
    assert!(!pcm.is_complete() && !pcm.is_stopped(), "still decoding");
    assert!(pcm.frames_ready() >= CHUNK_FRAMES as u64);
    let mut prefix = vec![0.0; 2 * 4096];
    assert_eq!(pcm.read(0, &mut prefix), 4096);
    let mut want = vec![0.0; 2 * 4096];
    full.read(0, &mut want);
    assert_eq!(prefix, want);
    release.send(()).expect("release");
    let done = job.join().expect("decode");
    assert!(done.is_complete() && done.frames_ready() == FRAMES as u64);
    assert!(pcm.is_complete(), "the early handle sees the full song");
}

/// SPEC-PLAY-001 AC7: cancel stops the decode; it fails if cancel does nothing.
#[test]
fn cancel_stops_the_decode() {
    let Some((job, release)) = blocked_job("flac") else {
        return;
    };
    let pcm = job.pcm().clone();
    job.cancel();
    release.send(()).expect("release");
    let err = job.join().expect_err("cancelled");
    assert!(matches!(err.kind, ErrorKind::Cancelled), "{err}");
    assert_eq!(pcm.stop_reason(), Some(StopReason::Cancelled));
    assert!(pcm.frames_ready() < FRAMES as u64);
}

/// SPEC-PLAY-001 AC7: dropping the job (opening another file) cancels it.
#[test]
fn dropping_the_job_cancels_it() {
    let Some((job, release)) = blocked_job("flac") else {
        return;
    };
    let pcm = job.pcm().clone();
    let dropper = std::thread::spawn(move || drop(job)); // sets cancel, then joins
    std::thread::sleep(Duration::from_millis(200));
    release.send(()).expect("release");
    dropper.join().expect("drop");
    assert_eq!(pcm.stop_reason(), Some(StopReason::Cancelled));
}

/// Review #3: a panicking progress callback ends the decode with an error, and the audio is
/// never left "decoding".
#[test]
fn panicking_progress_callback_is_an_error() {
    let Some(path) = fixture("flac") else { return };
    let err = open(&path)
        .expect("open")
        .decode(|_| panic!("progress"))
        .expect_err("panicked");
    assert!(matches!(err.kind, ErrorKind::Internal(_)), "{err}");
    let job = open(&path).expect("open").spawn(|_| panic!("progress"));
    let pcm = job.pcm().clone();
    assert!(matches!(
        job.join().map_err(|e| e.kind),
        Err(ErrorKind::Internal(_))
    ));
    assert_eq!(pcm.stop_reason(), Some(StopReason::Error));
}
