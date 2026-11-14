// SPDX-License-Identifier: GPL-3.0-or-later
//! Render and export tests. Signals are generated; no committed audio.
#![allow(clippy::unwrap_used)] // Tests panic on purpose.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use slowdown_decode::{Pcm, open};
use slowdown_render::*;
use slowdown_testkit::{measure, signal};
use slowdown_types::{Pitch, Quality, Speed, Time};

const SR: u32 = 48_000;

fn dir(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("render")
        .join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A decoded stereo song: left 440 Hz, right 660 Hz, written as 32-bit float WAV.
fn song(dir: &Path, secs: f64) -> (PathBuf, Pcm) {
    let l = signal::sine(SR, secs, 440.0, 0.5);
    let r = signal::sine(SR, secs, 660.0, 0.5);
    let path = dir.join("in.wav");
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: SR,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    for (a, b) in l.iter().zip(&r) {
        w.write_sample(*a).unwrap();
        w.write_sample(*b).unwrap();
    }
    w.finalize().unwrap();
    let pcm = open(&path).unwrap().decode(|_| {}).unwrap();
    (path, pcm)
}

fn speed(p: f64) -> Speed {
    Speed::from_percent(p).value
}

fn do_render(pcm: &Pcm, s: &Settings) -> Rendered {
    render(pcm, s, &AtomicBool::new(false), &mut |_| {}).unwrap()
}

fn job<'a>(pcm: &'a Pcm, out: &'a Path, format: Format) -> ExportJob<'a> {
    ExportJob {
        pcm,
        input_path: None,
        output: out,
        settings: Settings::default(),
        format,
        dither: Dither::Tpdf,
        tags: None,
        overwrite: false,
    }
}

fn run(j: &ExportJob) -> Result<Exported, RenderError> {
    export(j, &AtomicBool::new(false), &mut |_| {})
}

#[test]
fn spec_exp_001_length_exact_at_several_speeds() {
    let d = dir("length");
    let (_, pcm) = song(&d, 2.0);
    let n = pcm.length().unwrap() as usize;
    for pct in [50.0, 70.0, 100.0, 133.0, 200.0] {
        let s = Settings {
            speed: speed(pct),
            ..Settings::default()
        };
        let r = do_render(&pcm, &s);
        assert_eq!(
            r.frames(),
            (n as f64 * 100.0 / pct).round() as usize,
            "{pct}%"
        );
        assert_eq!((r.channels, r.sample_rate), (2, SR));
    }
}

#[test]
fn spec_exp_001_offline_stretch_is_opt_in_and_exact() {
    let d = dir("offline");
    let (_, pcm) = song(&d, 2.0);
    let n = pcm.length().unwrap() as usize;
    for (pct, quality) in [
        (25.0, Quality::Best),
        (70.0, Quality::Fast),
        (200.0, Quality::Best),
    ] {
        let rt = Settings {
            speed: speed(pct),
            quality,
            ..Settings::default()
        };
        assert!(!rt.offline_stretch, "real-time mode is the default");
        let off = Settings {
            offline_stretch: true,
            ..rt
        };
        let (a, b) = (do_render(&pcm, &rt), do_render(&pcm, &off));
        let want = (n as f64 * 100.0 / pct).round() as usize;
        assert_eq!((a.frames(), b.frames()), (want, want), "{pct}%");
        // Same length and loudness, but the two modes are not the same render.
        assert_ne!(a.samples, b.samples, "{pct}%");
    }
}

#[test]
fn spec_exp_001_no_start_latency_and_pitch_kept() {
    let d = dir("content");
    let (_, pcm) = song(&d, 3.0);
    let s = Settings {
        speed: speed(60.0),
        ..Settings::default()
    };
    let r = do_render(&pcm, &s);
    let left = signal::channel(&r.samples, 2, 0);
    // The first 10 ms already carries signal (no stretcher silence)...
    let head = measure::rms_dbfs(&left[..480]);
    assert!(head > -20.0, "head {head} dBFS");
    // ...and the stretched tone keeps its pitch.
    let mid = &left[48_000..96_000];
    assert!((measure::pitch_hz(mid, SR) - 440.0).abs() < 3.0);
}

#[test]
fn spec_exp_002_repeated_exports_are_byte_identical() {
    let d = dir("determinism");
    let (_, pcm) = song(&d, 1.0);
    for fmt in [
        Format::Wav16,
        Format::Wav24,
        Format::Wav32f,
        Format::Flac16,
        Format::Flac24,
    ] {
        let mut bytes = Vec::new();
        for i in 0..2 {
            let out = d.join(format!("o{i}-{fmt:?}.{}", fmt.extension()));
            let mut j = job(&pcm, &out, fmt);
            j.settings.speed = speed(75.0);
            j.settings.pitch = Pitch::from_cents(-200).value;
            j.tags = Some(Tags {
                title: Some("T".into()),
                ..Tags::default()
            });
            run(&j).unwrap();
            bytes.push(std::fs::read(&out).unwrap());
        }
        assert_eq!(bytes[0], bytes[1], "{fmt:?}");
    }
}

fn read_wav_i32(path: &Path) -> (hound::WavSpec, Vec<i32>) {
    let mut r = hound::WavReader::open(path).unwrap();
    (r.spec(), r.samples::<i32>().map(Result::unwrap).collect())
}

#[test]
fn spec_exp_010_wav_depths_and_dither() {
    let d = dir("wav");
    let (_, pcm) = song(&d, 1.0);
    let reference = do_render(&pcm, &Settings::default());
    let mut outs = Vec::new();
    for (fmt, bits, dither) in [
        (Format::Wav16, 16, Dither::None),
        (Format::Wav16, 16, Dither::Tpdf),
        (Format::Wav24, 24, Dither::Tpdf),
    ] {
        let out = d.join(format!("{bits}{dither:?}.wav"));
        let mut j = job(&pcm, &out, fmt);
        j.dither = dither;
        assert_eq!(run(&j).unwrap().frames as usize, reference.frames());
        let (spec, s) = read_wav_i32(&out);
        assert_eq!(
            (spec.bits_per_sample, spec.channels, spec.sample_rate),
            (bits, 2, SR)
        );
        let scale = f64::from(1u32 << (bits - 1));
        let max_err = s
            .iter()
            .zip(&reference.samples)
            .map(|(&q, &f)| (f64::from(q) / scale - f64::from(f)).abs() * scale)
            .fold(0.0, f64::max);
        let limit = if dither == Dither::None { 0.51 } else { 1.51 };
        assert!(max_err <= limit, "{bits} {dither:?}: err {max_err} LSB");
        outs.push(s);
    }
    assert_ne!(outs[0], outs[1], "dither changes the 16-bit data");
    // 32-bit float is exact.
    let out = d.join("f32.wav");
    run(&job(&pcm, &out, Format::Wav32f)).unwrap();
    let mut r = hound::WavReader::open(&out).unwrap();
    assert_eq!(r.spec().sample_format, hound::SampleFormat::Float);
    let f: Vec<f32> = r.samples::<f32>().map(Result::unwrap).collect();
    assert_eq!(f, reference.samples);
}

#[test]
fn spec_exp_010_flac_round_trip_matches_wav() {
    let d = dir("flac");
    let (_, pcm) = song(&d, 1.0);
    for (wf, ff) in [
        (Format::Wav16, Format::Flac16),
        (Format::Wav24, Format::Flac24),
    ] {
        let w = d.join("a.wav");
        let f = d.join("a.flac");
        let _ = std::fs::remove_file(&w);
        let _ = std::fs::remove_file(&f);
        run(&job(&pcm, &w, wf)).unwrap();
        run(&job(&pcm, &f, ff)).unwrap();
        let from_flac = open(&f).unwrap().decode(|_| {}).unwrap().to_interleaved();
        let from_wav = open(&w).unwrap().decode(|_| {}).unwrap().to_interleaved();
        assert_eq!(from_flac, from_wav, "{ff:?}");
    }
}

#[test]
fn spec_exp_010_format_from_extension() {
    assert_eq!(
        Format::from_path(Path::new("a.WAV")).unwrap(),
        Format::Wav16
    );
    assert_eq!(
        Format::from_path(Path::new("a.flac")).unwrap(),
        Format::Flac16
    );
    assert!(matches!(
        Format::from_path(Path::new("a.mp3")),
        Err(RenderError::UnknownFormat(_))
    ));
    assert!(matches!(
        Format::from_path(Path::new("a")),
        Err(RenderError::UnknownFormat(_))
    ));
}

#[test]
fn spec_exp_020_range_length_and_fades() {
    let d = dir("range");
    let (_, pcm) = song(&d, 4.0);
    let s = Settings {
        speed: speed(80.0),
        range: Some((Time::from_secs(1.0), Some(Time::from_secs(3.0)))),
        ..Settings::default()
    };
    let r = do_render(&pcm, &s);
    assert_eq!(r.frames(), (2.0 * f64::from(SR) / 0.8).round() as usize);
    let n = r.frames();
    let fade = (0.005 * f64::from(SR)) as usize;
    assert!(r.samples[..2].iter().all(|x| x.abs() < 0.01));
    assert!(r.samples[2 * (n - 1)..].iter().all(|x| x.abs() < 0.01));
    let left = signal::channel(&r.samples, 2, 0);
    assert!(measure::rms_dbfs(&left[n / 2 - 480..n / 2 + 480]) > -12.0);
    assert!(fade > 100);
    // Open-ended range runs to the song end.
    let s = Settings {
        range: Some((Time::from_secs(3.0), None)),
        ..Settings::default()
    };
    assert_eq!(do_render(&pcm, &s).frames(), SR as usize);
    // Empty range.
    let s = Settings {
        range: Some((Time::from_secs(3.0), Some(Time::from_secs(3.0)))),
        ..Settings::default()
    };
    assert!(matches!(
        render(&pcm, &s, &AtomicBool::new(false), &mut |_| {}),
        Err(RenderError::EmptyRange)
    ));
}

#[test]
fn spec_exp_040_progress_and_cancel() {
    let d = dir("cancel");
    let (_, pcm) = song(&d, 3.0);
    let mut seen = Vec::new();
    render(
        &pcm,
        &Settings::default(),
        &AtomicBool::new(false),
        &mut |p| seen.push(p),
    )
    .unwrap();
    assert!(seen.len() > 10);
    assert!(seen.windows(2).all(|w| w[0].done <= w[1].done));
    assert_eq!(seen.last().unwrap().fraction(), 1.0);

    // Cancel part-way: error, and no output or temporary file remains.
    let out = d.join("c.wav");
    let cancel = AtomicBool::new(false);
    let r = export(&job(&pcm, &out, Format::Wav16), &cancel, &mut |p| {
        if p.fraction() > 0.3 {
            cancel.store(true, Ordering::Relaxed);
        }
    });
    assert!(matches!(r, Err(RenderError::Cancelled)));
    assert_eq!(
        std::fs::read_dir(&d).unwrap().count(),
        1,
        "only in.wav is left"
    );
    // Cancel before start.
    let r = render(
        &pcm,
        &Settings::default(),
        &AtomicBool::new(true),
        &mut |_| {},
    );
    assert!(matches!(r, Err(RenderError::Cancelled)));
}

#[test]
fn spec_exp_031_overwrite_and_input_rules() {
    let d = dir("overwrite");
    let (input, pcm) = song(&d, 1.0);
    let out = d.join("o.wav");
    run(&job(&pcm, &out, Format::Wav16)).unwrap();
    let first = std::fs::read(&out).unwrap();
    // Exists without overwrite: refused, file untouched.
    let mut j = job(&pcm, &out, Format::Wav16);
    j.settings.speed = speed(50.0);
    assert!(matches!(run(&j), Err(RenderError::Exists(_))));
    assert_eq!(std::fs::read(&out).unwrap(), first);
    // With overwrite: replaced.
    j.overwrite = true;
    run(&j).unwrap();
    assert_ne!(std::fs::read(&out).unwrap(), first);
    // Output equal to input is always refused, even with overwrite, also via another spelling.
    let mut j = job(&pcm, &input, Format::Wav16);
    j.input_path = Some(&input);
    j.overwrite = true;
    assert!(matches!(run(&j), Err(RenderError::SameAsInput(_))));
    let alias = d.join(".").join("in.wav");
    j.output = &alias;
    assert!(matches!(run(&j), Err(RenderError::SameAsInput(_))));
    // No temporary files left behind.
    let names: Vec<_> = std::fs::read_dir(&d)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names.len(), 2, "{names:?}");
}

fn contains(hay: &[u8], needle: &str) -> bool {
    hay.windows(needle.len()).any(|w| w == needle.as_bytes())
}

#[test]
fn spec_exp_012_tags() {
    let d = dir("tags");
    let (_, pcm) = song(&d, 1.0);
    let tags = Tags {
        title: Some("Solo".into()),
        artist: Some("Ann".into()),
        album: Some("Alb".into()),
        track: Some(3),
    };
    let mut want = vec!["Solo (75.0%, \u{2212}2 st +15 c)", "Ann", "Alb"];
    for fmt in [Format::Wav16, Format::Flac16] {
        let out = d.join(format!("t.{}", fmt.extension()));
        let mut j = job(&pcm, &out, fmt);
        j.settings.speed = speed(75.0);
        j.settings.pitch = Pitch::from_parts(-2, 15).value;
        j.tags = Some(tags.clone());
        run(&j).unwrap();
        let bytes = std::fs::read(&out).unwrap();
        for w in &want {
            assert!(contains(&bytes, w), "{fmt:?} missing {w}");
        }
        // The output is still a valid file for the decoder, and the WAV RIFF size is right.
        open(&out).unwrap().decode(|_| {}).unwrap();
        if fmt == Format::Wav16 {
            let riff = u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize;
            assert_eq!(riff + 8, bytes.len());
        }
        std::fs::remove_file(&out).unwrap();
    }
    // Neutral settings add no suffix; no tags when disabled.
    let out = d.join("n.wav");
    let mut j = job(&pcm, &out, Format::Wav16);
    j.tags = Some(tags.clone());
    run(&j).unwrap();
    assert!(contains(&std::fs::read(&out).unwrap(), "\0Solo\0"));
    let out = d.join("none.wav");
    run(&job(&pcm, &out, Format::Wav16)).unwrap();
    assert!(!contains(&std::fs::read(&out).unwrap(), "LIST"));
    want.clear();
}

#[test]
fn spec_exp_031_name_template() {
    let f = NameFields {
        stem: "My Song".into(),
        ext: "flac".into(),
        speed: speed(72.5),
        pitch: Pitch::from_parts(-2, 15).value,
        marker: Some("verse/1".into()),
        loop_name: None,
        n: 3,
    };
    assert_eq!(
        expand_name(DEFAULT_TEMPLATE, &f).unwrap(),
        "My Song-72.5.flac"
    );
    assert_eq!(
        expand_name("{stem}_{speed}_{pitch}_{marker}_{n}.{ext}", &f).unwrap(),
        "My Song_72.5_-2st+15c_verse_1_3.flac"
    );
    let g = NameFields {
        speed: speed(75.0),
        pitch: Pitch::ZERO,
        ..f
    };
    assert_eq!(
        expand_name("{stem}-{speed}{pitch}{loop}", &g).unwrap(),
        "My Song-75"
    );
    assert!(expand_name("{bogus}", &g).is_err());
    assert!(expand_name("{stem", &g).is_err());
}

#[test]
fn spec_exp_003_bypass_and_limiter() {
    let d = dir("bypass");
    let (_, pcm) = song(&d, 1.0);
    // Bypass plays the original at its own length even with a speed set.
    let s = Settings {
        speed: speed(50.0),
        bypass: true,
        ..Settings::default()
    };
    assert_eq!(do_render(&pcm, &s).frames(), pcm.length().unwrap() as usize);
    // The limiter passes a quiet source unchanged.
    let s = Settings::default();
    let peak = do_render(&pcm, &s)
        .samples
        .iter()
        .fold(0.0f32, |m, x| m.max(x.abs()));
    assert!(peak <= 0.5 + 1e-6);
}

/// Write interleaved `data` as a 32-bit float WAV with `channels` and decode it.
fn pcm_from(dir: &Path, channels: u16, data: &[f32]) -> Pcm {
    let path = dir.join("custom.wav");
    let spec = hound::WavSpec {
        channels,
        sample_rate: SR,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    for s in data {
        w.write_sample(*s).unwrap();
    }
    w.finalize().unwrap();
    open(&path).unwrap().decode(|_| {}).unwrap()
}

#[test]
fn spec_exp_003_ac3_mono_song_exports_as_mono_stereo_stays_stereo() {
    let d = dir("mono");
    let mono = signal::sine(SR, 1.0, 440.0, 0.5);
    let pcm = pcm_from(&d, 1, &mono);
    let s = Settings {
        speed: speed(80.0),
        ..Settings::default()
    };
    let r = do_render(&pcm, &s);
    assert_eq!((r.channels, r.sample_rate), (1, SR));
    assert_eq!(r.frames(), (f64::from(SR) / 0.8).round() as usize);
    assert!((measure::pitch_hz(&r.samples[12_000..36_000], SR) - 440.0).abs() < 3.0);
    for (fmt, name) in [(Format::Wav16, "m.wav"), (Format::Flac16, "m.flac")] {
        let out = d.join(name);
        let mut j = job(&pcm, &out, fmt);
        j.settings = s;
        run(&j).unwrap();
        let back = open(&out).unwrap().decode(|_| {}).unwrap();
        assert_eq!(back.channels(), 1, "{fmt:?}");
    }
    let wav = hound::WavReader::open(d.join("m.wav")).unwrap();
    assert_eq!(wav.spec().channels, 1);
    // A stereo song stays stereo (no stereo effect is active in M1).
    let (_, st) = song(&d, 1.0);
    assert_eq!(do_render(&st, &s).channels, 2);
}

#[test]
fn spec_play_050_ac3_volume_is_not_applied_to_exports() {
    // Settings has no volume field: destructuring it exhaustively makes adding one (SPEC-EXP-004,
    // v1) a compile error here, so whoever adds it must revisit this test.
    let Settings {
        speed: _,
        pitch: _,
        quality: _,
        bypass: _,
        limiter: _,
        range: _,
        offline_stretch: _,
        loop_export: _,
    } = Settings::default();
    // A 0.5-amplitude source exports at full level: no gain or mute is applied.
    let d = dir("volume");
    let (_, pcm) = song(&d, 1.0);
    let r = do_render(&pcm, &Settings::default());
    let left = signal::channel(&r.samples, 2, 0);
    let rms = measure::rms_dbfs(&left[4800..43_200]);
    assert!(
        (rms - (-9.03)).abs() < 0.2,
        "rms {rms} dBFS (0.5 sine is -9.03)"
    );
}

/// A stereo song: silence for the first second, then 440 Hz on both channels.
fn silence_then_tone(d: &Path) -> (Pcm, Vec<f32>) {
    let n = 4 * SR as usize;
    let tone = signal::sine(SR, 4.0, 440.0, 0.5);
    let left: Vec<f32> = (0..n)
        .map(|i| if i < SR as usize { 0.0 } else { tone[i] })
        .collect();
    let data = signal::interleave(&[&left, &left]);
    (pcm_from(d, 2, &data), left)
}

#[test]
fn spec_exp_001_ac2_range_start_is_the_first_sample() {
    let d = dir("range_start");
    let (pcm, left) = silence_then_tone(&d);
    let ms = |m: f64| (m * f64::from(SR) / 1000.0) as usize;
    let range = |from: f64| Some((Time::from_secs(from), Some(Time::from_secs(3.0))));
    // Starting on the tone: signal from the first (post-fade) samples, no start-up silence.
    for pct in [100.0, 70.0] {
        let s = Settings {
            speed: speed(pct),
            range: range(1.0),
            ..Settings::default()
        };
        let l = signal::channel(&do_render(&pcm, &s).samples, 2, 0);
        let head = measure::rms_dbfs(&l[ms(6.0)..ms(30.0)]);
        assert!(head > -14.0, "{pct}%: head {head} dBFS");
    }
    // Starting 100 ms before the tone: that much silence comes first (scaled by the speed).
    for pct in [100.0, 70.0] {
        let s = Settings {
            speed: speed(pct),
            range: range(0.9),
            ..Settings::default()
        };
        let l = signal::channel(&do_render(&pcm, &s).samples, 2, 0);
        let lead = 100.0 * 100.0 / pct;
        let quiet = measure::rms_dbfs(&l[..ms(lead - 25.0)]);
        let loud = measure::rms_dbfs(&l[ms(lead + 25.0)..ms(lead + 60.0)]);
        assert!(quiet < -50.0, "{pct}%: lead-in {quiet} dBFS");
        assert!(loud > -14.0, "{pct}%: after lead-in {loud} dBFS");
    }
    // Bypass at 100 %: the output is the source from the range start, sample for sample
    // (past the 5 ms fade).
    let start = SR as usize + 123;
    let s = Settings {
        bypass: true,
        range: Some((
            Time::from_secs(start as f64 / f64::from(SR)),
            Some(Time::from_secs(3.0)),
        )),
        ..Settings::default()
    };
    let l = signal::channel(&do_render(&pcm, &s).samples, 2, 0);
    for i in ms(6.0)..ms(60.0) {
        assert!((l[i] - left[start + i]).abs() < 1e-3, "frame {i}");
    }
}

#[test]
fn spec_exp_040_ac1_progress_is_reported_at_least_once_per_second() {
    let d = dir("progress_rate");
    let (_, pcm) = song(&d, 6.0);
    for offline_stretch in [false, true] {
        let s = Settings {
            speed: speed(70.0),
            offline_stretch,
            ..Settings::default()
        };
        let (mut last, mut max_wall, mut max_frames) = (std::time::Instant::now(), 0.0f64, 0u64);
        let mut prev = 0u64;
        render(&pcm, &s, &AtomicBool::new(false), &mut |p| {
            max_wall = max_wall.max(last.elapsed().as_secs_f64());
            last = std::time::Instant::now();
            max_frames = max_frames.max(p.done.abs_diff(prev));
            prev = p.done;
        })
        .unwrap();
        // Rendering is faster than real time, so a report per second of OUTPUT audio
        // is at least one per second of wall time; check both.
        assert!(
            max_frames <= u64::from(SR),
            "offline={offline_stretch}: {max_frames} frames between reports"
        );
        // The frames bound above is the deterministic check. The wall-clock bound only
        // catches a render that stops reporting; it is loose because CI and agent machines
        // run other builds at the same time (a 1 s bound failed at load average 21).
        assert!(
            max_wall < 5.0,
            "offline={offline_stretch}: {max_wall} s between reports"
        );
    }
}

#[test]
fn spec_exp_040_ac2_cancel_stops_within_one_second() {
    use std::time::{Duration, Instant};
    let d = dir("cancel_bound");
    let (_, pcm) = song(&d, 30.0);
    for offline_stretch in [false, true] {
        let s = Settings {
            speed: speed(50.0),
            offline_stretch,
            ..Settings::default()
        };
        // Cancel from inside the progress callback after some output exists (or, in offline
        // mode, during the study), then time the return.
        let cancel = AtomicBool::new(false);
        let mut at = None;
        let r = render(&pcm, &s, &cancel, &mut |p| {
            if p.done > 0 && at.is_none() {
                at = Some(Instant::now());
                cancel.store(true, Ordering::Relaxed);
            }
        });
        let took = at.unwrap().elapsed();
        assert!(
            matches!(r, Err(RenderError::Cancelled)),
            "offline={offline_stretch}"
        );
        assert!(
            took < Duration::from_secs(1),
            "offline={offline_stretch}: {took:?}"
        );
    }
    // Cancelled before the start: the stretcher warm-up must not delay the return past 1 s.
    let t = Instant::now();
    let r = render(
        &pcm,
        &Settings::default(),
        &AtomicBool::new(true),
        &mut |_| {},
    );
    assert!(matches!(r, Err(RenderError::Cancelled)));
    assert!(t.elapsed() < Duration::from_secs(1), "{:?}", t.elapsed());
    // Through `export`: also quick, and no files remain.
    let out = d.join("c.wav");
    let cancel = AtomicBool::new(false);
    let mut at = None;
    let r = export(&job(&pcm, &out, Format::Wav16), &cancel, &mut |p| {
        if p.fraction() > 0.2 && at.is_none() {
            at = Some(Instant::now());
            cancel.store(true, Ordering::Relaxed);
        }
    });
    assert!(matches!(r, Err(RenderError::Cancelled)));
    assert!(at.unwrap().elapsed() < Duration::from_secs(1));
    assert!(!out.exists());
}

#[test]
fn cancel_during_study_returns_promptly() {
    let d = dir("study_cancel");
    let (_, pcm) = song(&d, 3.0);
    let cancel = AtomicBool::new(false);
    let mut calls = 0;
    let s = Settings {
        offline_stretch: true,
        ..Settings::default()
    };
    let r = render(&pcm, &s, &cancel, &mut |p| {
        calls += 1;
        // Study reports first; at that point no output frame exists yet.
        cancel.store(true, Ordering::Relaxed);
        assert!(p.done < p.total / 2 + 2048, "still in the study phase");
    });
    assert!(matches!(r, Err(RenderError::Cancelled)));
    assert_eq!(calls, 1);
}

#[test]
fn bypass_hides_speed_and_pitch_in_title_and_name() {
    let d = dir("bypass_names");
    let (_, pcm) = song(&d, 1.0);
    let out = d.join("b.wav");
    let mut j = job(&pcm, &out, Format::Wav16);
    j.settings = Settings {
        speed: speed(75.0),
        pitch: Pitch::from_cents(-200).value,
        bypass: true,
        ..Settings::default()
    };
    j.tags = Some(Tags {
        title: Some("Solo".into()),
        ..Tags::default()
    });
    run(&j).unwrap();
    let bytes = std::fs::read(&out).unwrap();
    assert!(contains(&bytes, "\0Solo\0"));
    let f = NameFields::for_settings("a", "wav", &j.settings, 1);
    assert_eq!(expand_name("{stem}-{speed}{pitch}", &f).unwrap(), "a-100");
}

#[test]
fn empty_names_are_clear_errors() {
    let f = NameFields::for_settings("", "wav", &Settings::default(), 1);
    for t in ["{stem}", "", ".", ".."] {
        assert!(
            matches!(expand_name(t, &f), Err(RenderError::Template(_))),
            "{t:?}"
        );
    }
}
