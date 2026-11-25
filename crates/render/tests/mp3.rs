// SPDX-License-Identifier: GPL-3.0-or-later
//! MP3 export (SPEC-EXP-011 AC3). Runs with and without the `mp3` feature; signals are generated.
#![allow(clippy::unwrap_used)] // Tests panic on purpose.

use std::path::Path;

use lento_render::*;

#[cfg(not(feature = "mp3"))]
#[test]
fn spec_exp_011_without_the_feature_the_error_names_it() {
    let e = Format::from_path(Path::new("x.mp3")).unwrap_err();
    let text = e.to_string();
    assert!(text.contains("mp3") && text.contains("feature"), "{text}");
    assert!(matches!(e, RenderError::Encode(_)));
}

#[cfg(feature = "mp3")]
mod with_feature {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::AtomicBool;

    use lento_decode::{Pcm, open};
    use lento_testkit::{measure, signal};

    fn dir(name: &str) -> PathBuf {
        let d = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join("mp3")
            .join(name);
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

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

    fn export_mp3(
        pcm: &Pcm,
        out: &Path,
        format: Format,
        tags: Option<Tags>,
    ) -> Result<(), RenderError> {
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
        export(&job, &AtomicBool::new(false), &mut |_| {}).map(|_| ())
    }

    #[test]
    fn spec_exp_011_default_is_vbr_2() {
        assert_eq!(
            Format::from_path(Path::new("a.MP3")).unwrap(),
            Format::Mp3(Mp3Mode::Vbr(2))
        );
        assert_eq!(Format::Mp3(Mp3Mode::Vbr(2)).extension(), "mp3");
    }

    #[test]
    fn spec_exp_011_out_of_range_settings_are_errors() {
        let d = dir("range");
        let pcm = song(&d, 44_100, 0.5);
        for m in [Mp3Mode::Vbr(10), Mp3Mode::Cbr(127), Mp3Mode::Cbr(321)] {
            let r = export_mp3(&pcm, &d.join("x.mp3"), Format::Mp3(m), None);
            assert!(matches!(r, Err(RenderError::Encode(_))), "{m:?}");
            assert!(!d.join("x.mp3").exists());
        }
    }

    #[test]
    fn spec_exp_011_round_trip_exact_length_and_pitch() {
        for in_rate in [44_100u32, 48_000, 96_000] {
            let d = dir(&format!("rt-{in_rate}"));
            let pcm = song(&d, in_rate, 2.0);
            let out = d.join("o.mp3");
            export_mp3(&pcm, &out, Format::Mp3(Mp3Mode::Vbr(2)), None).unwrap();
            let back = open(&out).unwrap().decode(|_| {}).unwrap();
            // 96 kHz is not an MPEG rate: it is resampled to 48 kHz.
            let rate = if in_rate == 96_000 { 48_000 } else { in_rate };
            assert_eq!(back.sample_rate(), rate);
            let want = u64::from(rate) * 2;
            let n = back.length().unwrap();
            assert!(
                n.abs_diff(want) <= u64::from(rate) / 1000,
                "{in_rate}: {n} vs {want}"
            );
            let s = back.to_interleaved();
            let left = signal::channel(&s, 2, 0);
            let mid = &left[rate as usize / 2..rate as usize];
            assert!(
                measure::pitch_cents(mid, rate, 440.0).abs() < 3.0,
                "{in_rate}"
            );
        }
    }

    #[test]
    fn spec_exp_011_cbr_bitrate_within_5_percent() {
        let d = dir("cbr");
        let pcm = song(&d, 44_100, 4.0);
        for kbps in [128u16, 192, 320] {
            let out = d.join(format!("o{kbps}.mp3"));
            export_mp3(&pcm, &out, Format::Mp3(Mp3Mode::Cbr(kbps)), None).unwrap();
            let bits = std::fs::metadata(&out).unwrap().len() as f64 * 8.0;
            let rate = bits / 4.0 / 1000.0;
            assert!(
                (rate - f64::from(kbps)).abs() / f64::from(kbps) < 0.05,
                "{kbps}: {rate}"
            );
        }
    }

    #[test]
    fn spec_exp_031_cancel_leaves_nothing() {
        let d = dir("cancel");
        let pcm = song(&d, 44_100, 1.0);
        let out = d.join("o.mp3");
        // Before anything runs, and from the last progress call (the encoder's turn).
        for late in [false, true] {
            let cancel = AtomicBool::new(!late);
            let job = ExportJob {
                pcm: &pcm,
                input_path: None,
                output: &out,
                settings: Settings::default(),
                format: Format::Mp3(Mp3Mode::Vbr(2)),
                dither: Dither::Tpdf,
                tags: None,
                overwrite: true,
            };
            let r = export(&job, &cancel, &mut |p| {
                if late && p.done >= p.total {
                    cancel.store(true, std::sync::atomic::Ordering::SeqCst);
                }
            });
            assert!(matches!(r, Err(RenderError::Cancelled)), "late={late}");
            let left: Vec<_> = std::fs::read_dir(&d)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .filter(|n| n != "in.wav")
                .collect();
            assert!(left.is_empty(), "late={late}: {left:?}");
        }
    }

    #[test]
    fn spec_exp_012_tags_and_determinism() {
        let d = dir("tags");
        let pcm = song(&d, 44_100, 1.0);
        let t = Tags {
            title: Some("Solo".into()),
            artist: Some("Anna".into()),
            album: Some("Etudes".into()),
            track: Some(3),
        };
        let (a, b) = (d.join("a.mp3"), d.join("b.mp3"));
        export_mp3(&pcm, &a, Format::Mp3(Mp3Mode::Vbr(2)), Some(t.clone())).unwrap();
        export_mp3(&pcm, &b, Format::Mp3(Mp3Mode::Vbr(2)), Some(t)).unwrap();
        let info = open(&a).unwrap().info().clone();
        assert_eq!(info.title.as_deref(), Some("Solo"));
        assert_eq!(info.artist.as_deref(), Some("Anna"));
        assert_eq!(info.album.as_deref(), Some("Etudes"));
        let raw = std::fs::read(&a).unwrap();
        assert!(raw.windows(4).any(|w| w == b"TRCK"));
        assert_eq!(info.title.as_deref(), Some("Solo"));
        // Byte-identical for the same input (ADR 0007 spike).
        assert_eq!(std::fs::read(&a).unwrap(), std::fs::read(&b).unwrap());
    }
}
