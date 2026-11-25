// SPDX-License-Identifier: GPL-3.0-or-later
//! Ogg Vorbis and Opus export (SPEC-EXP-011 AC1/AC2, EXP-012, EXP-002). Signals are generated.
//! Determinism: both encoders are byte-identical for the same input and fixed serial, so the
//! tests check the file bytes as well as the decoded samples.
#![allow(clippy::unwrap_used)] // Tests panic on purpose.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use lento_decode::{Pcm, open};
use lento_render::*;
use lento_testkit::{measure, signal};

fn dir(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("compressed")
        .join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A decoded stereo song at `sr` (left 440 Hz, right 660 Hz).
fn song(dir: &Path, sr: u32, secs: f64) -> Pcm {
    let l = signal::sine(sr, secs, 440.0, 0.5);
    let r = signal::sine(sr, secs, 660.0, 0.5);
    let path = dir.join("in.wav");
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: sr,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    for (a, b) in l.iter().zip(&r) {
        w.write_sample(*a).unwrap();
        w.write_sample(*b).unwrap();
    }
    w.finalize().unwrap();
    open(&path).unwrap().decode(|_| {}).unwrap()
}

fn tags() -> Tags {
    Tags {
        title: Some("Solo".into()),
        artist: Some("Anna".into()),
        album: Some("Etudes".into()),
        track: Some(3),
    }
}

fn export_to(
    pcm: &Pcm,
    out: &Path,
    format: Format,
    tags: Option<Tags>,
    cancel: &AtomicBool,
) -> Result<Exported, RenderError> {
    let job = ExportJob {
        pcm,
        input_path: None,
        output: out,
        settings: Settings::default(),
        format,
        dither: Dither::Tpdf,
        tags,
        overwrite: true,
    };
    export(&job, cancel, &mut |_| {})
}

fn formats() -> [(Format, &'static str); 2] {
    [
        (Format::Ogg { quality: 6 }, "ogg"),
        (Format::Opus { kbps: 128 }, "opus"),
    ]
}

#[test]
fn spec_exp_011_defaults_and_extensions() {
    assert_eq!(
        Format::from_path(Path::new("a.OGG")).unwrap(),
        Format::Ogg { quality: 6 }
    );
    assert_eq!(
        Format::from_path(Path::new("a.opus")).unwrap(),
        Format::Opus { kbps: 128 }
    );
    assert_eq!(Format::Ogg { quality: 6 }.extension(), "ogg");
    assert_eq!(Format::Opus { kbps: 128 }.extension(), "opus");
}

#[test]
fn spec_exp_011_out_of_range_settings_are_errors() {
    let d = dir("range");
    let pcm = song(&d, 44_100, 0.5);
    for f in [
        Format::Ogg { quality: 11 },
        Format::Opus { kbps: 31 },
        Format::Opus { kbps: 257 },
    ] {
        let r = export_to(&pcm, &d.join("x.out"), f, None, &AtomicBool::new(false));
        assert!(matches!(r, Err(RenderError::Encode(_))), "{f:?}");
        assert!(!d.join("x.out").exists());
    }
}

#[test]
fn spec_exp_011_round_trip_length_pitch_and_resample() {
    for (format, ext) in formats() {
        for in_rate in [44_100, 48_000, 96_000] {
            let d = dir(&format!("rt-{ext}-{in_rate}"));
            let pcm = song(&d, in_rate, 2.0);
            let out = d.join(format!("o.{ext}"));
            let e = export_to(&pcm, &out, format, None, &AtomicBool::new(false)).unwrap();
            // Opus is always 48 kHz; Vorbis keeps the source rate.
            let want_rate = if ext == "opus" { 48_000 } else { in_rate };
            let want = u64::from(want_rate) * 2;
            let tol = 1; // sample-exact: at most one frame off
            // `frames` counts rendered frames at the source rate.
            assert_eq!(e.frames, u64::from(in_rate) * 2, "{ext}");
            let back = open(&out).unwrap().decode(|_| {}).unwrap();
            assert_eq!(back.sample_rate(), want_rate, "{ext} {in_rate}");
            let n = back.length().unwrap();
            assert!(n.abs_diff(want) <= tol, "{ext} {in_rate}: {n} vs {want}");
            let s = back.to_interleaved();
            let left = signal::channel(&s, 2, 0);
            let mid = &left[want_rate as usize / 2..want_rate as usize];
            let c = measure::pitch_cents(mid, want_rate, 440.0);
            assert!(c.abs() < 3.0, "{ext} {in_rate}: {c} cents");
        }
    }
}

#[test]
fn spec_exp_012_tags_and_title_suffix() {
    for (format, ext) in formats() {
        let d = dir(&format!("tags-{ext}"));
        let pcm = song(&d, 48_000, 1.0);
        let out = d.join(format!("o.{ext}"));
        let job = ExportJob {
            pcm: &pcm,
            input_path: None,
            output: &out,
            settings: Settings {
                speed: lento_types::Speed::from_percent(75.0).value,
                ..Settings::default()
            },
            format,
            dither: Dither::Tpdf,
            tags: Some(tags()),
            overwrite: true,
        };
        export(&job, &AtomicBool::new(false), &mut |_| {}).unwrap();
        let info = open(&out).unwrap().info().clone();
        assert_eq!(info.title.as_deref(), Some("Solo (75.0%)"), "{ext}");
        assert_eq!(info.artist.as_deref(), Some("Anna"), "{ext}");
        assert_eq!(info.album.as_deref(), Some("Etudes"), "{ext}");
        // Vorbis comments are plain text in the stream: the track number is there too.
        let raw = std::fs::read(&out).unwrap();
        assert!(
            raw.windows(13).any(|w| w == b"TRACKNUMBER=3"),
            "{ext} track"
        );
        // Without tags: none written.
        export_to(&pcm, &out, format, None, &AtomicBool::new(false)).unwrap();
        assert_eq!(open(&out).unwrap().info().title, None, "{ext}");
    }
}

#[test]
fn spec_exp_031_cancel_leaves_nothing() {
    for (format, ext) in formats() {
        let d = dir(&format!("cancel-{ext}"));
        let pcm = song(&d, 48_000, 1.0);
        let out = d.join(format!("o.{ext}"));
        // Cancel before anything runs, and from the last progress call: the render is done by
        // then, so the encoder's own cancel check and the temp-file clean-up run.
        for late in [false, true] {
            let cancel = AtomicBool::new(!late);
            let job = ExportJob {
                pcm: &pcm,
                input_path: None,
                output: &out,
                settings: Settings::default(),
                format,
                dither: Dither::Tpdf,
                tags: None,
                overwrite: true,
            };
            let r = export(&job, &cancel, &mut |p| {
                if late && p.done >= p.total {
                    cancel.store(true, Ordering::SeqCst);
                }
            });
            assert!(
                matches!(r, Err(RenderError::Cancelled)),
                "{ext} late={late}"
            );
            let left: Vec<_> = std::fs::read_dir(&d)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .filter(|n| n != "in.wav")
                .collect();
            assert!(left.is_empty(), "{ext} late={late}: {left:?}");
        }
    }
}

#[test]
fn spec_exp_002_same_input_same_output() {
    for (format, ext) in formats() {
        let d = dir(&format!("det-{ext}"));
        let pcm = song(&d, 48_000, 1.0);
        let (a, b) = (d.join(format!("a.{ext}")), d.join(format!("b.{ext}")));
        let c = AtomicBool::new(false);
        export_to(&pcm, &a, format, Some(tags()), &c).unwrap();
        export_to(&pcm, &b, format, Some(tags()), &c).unwrap();
        assert_eq!(
            std::fs::read(&a).unwrap(),
            std::fs::read(&b).unwrap(),
            "{ext} bytes"
        );
        let da = open(&a).unwrap().decode(|_| {}).unwrap().to_interleaved();
        let db = open(&b).unwrap().decode(|_| {}).unwrap().to_interleaved();
        assert_eq!(da, db, "{ext} samples");
    }
}
