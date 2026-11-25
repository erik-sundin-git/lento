// SPDX-License-Identifier: GPL-3.0-or-later
//! Split by markers (SPEC-EXP-023). Signals are generated; no committed audio.
#![allow(clippy::unwrap_used)] // Tests panic on purpose.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use lento_decode::open;
use lento_render::*;
use lento_testkit::signal;
use lento_types::Time;

const SR: u32 = 48_000;

fn t(s: f64) -> Time {
    Time::from_secs(s)
}

fn mk(label: &str, s: f64) -> Marker {
    Marker {
        label: label.into(),
        time: t(s),
    }
}

fn dir(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("render-split")
        .join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn regions_run_marker_to_marker_and_the_last_to_the_end() {
    let r = split_regions(&[mk("a", 2.0), mk("b", 5.0), mk("c", 8.0)], t(10.0));
    // 2 s before the first marker is over 1 s: its own region. N markers give N + 1 regions.
    let got: Vec<(&str, f64, f64)> = r
        .iter()
        .map(|r| (r.label.as_str(), r.from.secs(), r.to.secs()))
        .collect();
    assert_eq!(
        got,
        [
            ("start", 0.0, 2.0),
            ("a", 2.0, 5.0),
            ("b", 5.0, 8.0),
            ("c", 8.0, 10.0)
        ]
    );
    // Not over 1 s before the first marker: N regions. Exactly 1 s is not over.
    for first in [0.0, 0.4, 1.0] {
        let r = split_regions(&[mk("a", first), mk("b", 5.0)], t(10.0));
        assert_eq!(r.len(), 2, "first marker at {first}");
        assert_eq!((r[0].from.secs(), r[0].label.as_str()), (first, "a"));
    }
    // Unsorted input is sorted; markers at or past the end and empty regions are dropped.
    let r = split_regions(
        &[mk("z", 12.0), mk("b", 6.0), mk("a", 1.5), mk("dup", 6.0)],
        t(10.0),
    );
    assert_eq!(
        r.len(),
        3,
        "start, a, b (dup has no length), z is past the end"
    );
    assert_eq!(r[1].to.secs(), 6.0);
    assert!(split_regions(&[], t(10.0)).is_empty());
}

#[test]
fn names_use_the_marker_and_never_collide() {
    let regions = split_regions(
        &[mk("Verse", 2.0), mk("Verse", 5.0), mk("a/b", 8.0)],
        t(10.0),
    );
    let n = split_names(
        &regions,
        "{stem}-{n}-{marker}.{ext}",
        "song",
        "wav",
        &Settings::default(),
    )
    .unwrap();
    assert_eq!(
        n,
        [
            "song-1-start.wav",
            "song-2-Verse.wav",
            "song-3-Verse.wav",
            "song-4-a_b.wav"
        ]
    );
    let n = split_names(
        &regions,
        "{marker}.{ext}",
        "song",
        "wav",
        &Settings::default(),
    )
    .unwrap();
    assert_eq!(n, ["start.wav", "Verse.wav", "Verse-2.wav", "a_b.wav"]);
    assert!(split_names(&regions, "{bogus}", "s", "wav", &Settings::default()).is_err());
}

#[test]
fn one_file_per_region_with_the_right_content_and_length() {
    let d = dir("files");
    // 6 s: 440 Hz on the left for the first 3 s, then 880 Hz. Markers at 1.5 and 3.
    let l: Vec<f32> = [
        signal::sine(SR, 3.0, 440.0, 0.4),
        signal::sine(SR, 3.0, 880.0, 0.4),
    ]
    .concat();
    let path = d.join("in.wav");
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: SR,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    for s in &l {
        w.write_sample(*s).unwrap();
        w.write_sample(*s).unwrap();
    }
    w.finalize().unwrap();
    let pcm = open(&path).unwrap().decode(|_| {}).unwrap();
    let job = ExportJob {
        pcm: &pcm,
        input_path: Some(&path),
        output: &d.join("unused.wav"),
        settings: Settings::default(),
        format: Format::Wav16,
        dither: Dither::Tpdf,
        tags: None,
        overwrite: false,
    };
    let out = SplitOutput {
        template: "{stem}-{marker}.{ext}",
        stem: "in",
        dir: &d,
    };
    let done = export_split(
        &job,
        &[mk("intro", 1.5), mk("verse", 3.0)],
        t(6.0),
        out,
        &AtomicBool::new(false),
        &mut |_, _| {},
    )
    .unwrap();
    let names: Vec<String> = done
        .iter()
        .map(|e| e.path.file_name().unwrap().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["in-start.wav", "in-intro.wav", "in-verse.wav"]);
    let frames: Vec<u64> = done.iter().map(|e| e.frames).collect();
    assert_eq!(
        frames,
        [72_000, 72_000, 144_000],
        "1.5 s, 1.5 s and the last 3 s"
    );
    // The second file is the 440 Hz half, the third the 880 Hz one.
    for (e, hz) in [(&done[1], 440.0), (&done[2], 880.0)] {
        let p = open(&e.path).unwrap().decode(|_| {}).unwrap();
        let mut buf = vec![0.0f32; 2 * 20_000];
        assert_eq!(p.read(10_000, &mut buf), 20_000);
        let left = signal::channel(&buf, 2, 0);
        let got = lento_testkit::measure::pitch_hz(&left, SR);
        assert!((got - hz).abs() < 3.0, "{hz}: {got}");
    }
    // Without overwrite, a second run is refused instead of replacing the files.
    let again = export_split(
        &job,
        &[mk("intro", 1.5), mk("verse", 3.0)],
        t(6.0),
        out,
        &AtomicBool::new(false),
        &mut |_, _| {},
    );
    assert!(matches!(again, Err(RenderError::Exists(_))));
}

#[test]
fn names_differing_only_in_case_or_unsafe_characters_do_not_collide() {
    let regions = split_regions(
        &[mk("Verse", 2.0), mk("verse", 5.0), mk("a:b*c?", 8.0)],
        t(10.0),
    );
    let n = split_names(&regions, "{marker}.{ext}", "s", "wav", &Settings::default()).unwrap();
    assert_eq!(n, ["start.wav", "Verse.wav", "verse-2.wav", "a_b_c_.wav"]);
    let n = split_names(&regions, "{marker}", "s", "wav", &Settings::default()).unwrap();
    assert_eq!(n[2], "verse-2");
    let f = NameFields {
        marker: Some("x\"<>|\u{1}y".into()),
        ..NameFields::for_settings("s", "wav", &Settings::default(), 1)
    };
    assert_eq!(expand_name("{marker}", &f).unwrap(), "x_____y");
}

#[test]
fn an_existing_target_stops_the_split_before_anything_is_written() {
    let d = dir("exists");
    let pcm = {
        let path = d.join("in.wav");
        let spec = hound::WavSpec {
            channels: 2,
            sample_rate: SR,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Float,
        };
        let mut w = hound::WavWriter::create(&path, spec).unwrap();
        for _ in 0..SR * 4 * 2 {
            w.write_sample(0.1f32).unwrap();
        }
        w.finalize().unwrap();
        open(&path).unwrap().decode(|_| {}).unwrap()
    };
    let job = ExportJob {
        pcm: &pcm,
        input_path: None,
        output: &d.join("unused.wav"),
        settings: Settings::default(),
        format: Format::Wav16,
        dither: Dither::Tpdf,
        tags: None,
        overwrite: false,
    };
    let out = SplitOutput {
        template: "{marker}.{ext}",
        stem: "in",
        dir: &d,
    };
    // The LAST region's file exists: nothing may be written for the earlier ones.
    std::fs::write(d.join("b.wav"), b"x").unwrap();
    let r = export_split(
        &job,
        &[mk("a", 1.0), mk("b", 2.0)],
        t(4.0),
        out,
        &AtomicBool::new(false),
        &mut |_, _| {},
    );
    assert!(matches!(r, Err(RenderError::Exists(_))));
    assert!(!d.join("a.wav").exists() && !d.join("start.wav").exists());
}
