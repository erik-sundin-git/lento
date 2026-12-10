// SPDX-License-Identifier: GPL-3.0-or-later
#![allow(clippy::unwrap_used)]
//! M4-18: SPEC-EXP-030 AC1-AC3, EXP-031 AC2, EXP-040 AC1/AC2.

use super::*;
use crate::DEFAULT_TEMPLATE;
use crate::{StemLevel, StemPcm, mix_stems};
use lento_types::Speed;

fn wav(dir: &Path, name: &str, secs: u32) -> PathBuf {
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: 8000,
        bits_per_sample: 16,
        sample_format: hound::SampleFormat::Int,
    };
    let p = dir.join(name);
    let mut w = hound::WavWriter::create(&p, spec).unwrap();
    for i in 0..8000 * secs {
        let s = ((i % 80) as i16 - 40) * 100;
        w.write_sample(s).unwrap();
        w.write_sample(s).unwrap();
    }
    w.finalize().unwrap();
    p
}

/// Half speed, so the render runs twice as long as the song.
fn slow() -> Settings {
    Settings {
        speed: Speed::from_percent(50.0).value,
        ..Settings::default()
    }
}

fn request(song: PathBuf, out: PathBuf) -> Request {
    Request {
        song,
        out,
        settings: Settings::default(),
        format: Format::Wav16,
        overwrite: false,
        stems: None,
    }
}

fn finish(r: &mut Running) -> Vec<Update> {
    let end = Instant::now() + Duration::from_secs(60);
    let mut all = Vec::new();
    while !r.finished() {
        assert!(Instant::now() < end, "export did not finish");
        all.extend(r.poll());
        std::thread::sleep(Duration::from_millis(10));
    }
    all
}

#[test]
fn every_format_exports_in_the_background() {
    let d = tempfile::tempdir().unwrap();
    let song = wav(d.path(), "a.wav", 1);
    let all = [
        Format::Wav16,
        Format::Wav24,
        Format::Wav32f,
        Format::Flac16,
        Format::Flac24,
        Format::Ogg { quality: 6 },
        Format::Opus { kbps: 128 },
    ];
    for (i, format) in all.into_iter().enumerate() {
        let out = d.path().join(format!("o{i}.{}", format.extension()));
        let mut req = request(song.clone(), out.clone());
        req.format = format;
        let mut r = Running::start(req);
        let ups = finish(&mut r);
        assert_eq!(ups.last(), Some(&Update::Done(out.clone())), "{format:?}");
        assert!(out.metadata().unwrap().len() > 100, "{format:?}");
    }
}

#[test]
fn an_existing_file_needs_a_confirmation_and_is_kept_without_it() {
    let d = tempfile::tempdir().unwrap();
    let song = wav(d.path(), "a.wav", 1);
    let out = d.path().join("o.wav");
    std::fs::write(&out, b"keep").unwrap();
    let mut req = request(song, out.clone());
    assert!(req.needs_confirm());
    let mut r = Running::start(req.clone());
    assert!(matches!(finish(&mut r).last(), Some(Update::Failed(_))));
    assert_eq!(std::fs::read(&out).unwrap(), b"keep");
    req.overwrite = true;
    assert!(!req.needs_confirm());
    let mut r = Running::start(req);
    assert!(matches!(finish(&mut r).last(), Some(Update::Done(_))));
    assert!(std::fs::read(&out).unwrap().len() > 100);
}

#[test]
fn cancel_stops_within_a_second_and_leaves_no_file() {
    let d = tempfile::tempdir().unwrap();
    let song = wav(d.path(), "long.wav", 600);
    let out = d.path().join("o.wav");
    let mut req = request(song, out);
    req.settings = slow();
    let mut r = Running::start(req);
    // Wait for rendering to start (a progress report), then cancel.
    // Hang guards only: the export runs at a lower priority, so on a loaded machine it is slow.
    let end = Instant::now() + Duration::from_secs(180);
    let mut seen = false;
    while !seen {
        assert!(Instant::now() < end);
        seen = r.poll().iter().any(|u| matches!(u, Update::Progress(_)));
        std::thread::sleep(Duration::from_millis(5));
    }
    let t = Instant::now();
    r.cancel();
    let ups = finish(&mut r);
    assert!(t.elapsed() < Duration::from_secs(1), "{:?}", t.elapsed());
    assert_eq!(
        ups.last(),
        Some(&Update::Cancelled),
        "cancel landed after the end"
    );
    let n = std::fs::read_dir(d.path()).unwrap().count();
    assert_eq!(n, 1, "no output or .part left");
}

#[test]
fn progress_comes_at_least_once_a_second() {
    let d = tempfile::tempdir().unwrap();
    let song = wav(d.path(), "long.wav", 40);
    let mut req = request(song, d.path().join("o.wav"));
    req.settings = slow();
    let mut r = Running::start(req);
    let mut stamps = Vec::new();
    let end = Instant::now() + Duration::from_secs(240);
    while !r.finished() {
        assert!(Instant::now() < end);
        if r.poll().iter().any(|u| matches!(u, Update::Progress(_))) {
            stamps.push(Instant::now());
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(stamps.len() >= 5, "only {} progress reports", stamps.len());
    let worst = stamps
        .windows(2)
        .map(|w| w[1] - w[0])
        .max()
        .unwrap_or_default();
    assert!(worst < Duration::from_secs(1), "gap {worst:?}");
}

#[test]
fn a_failing_file_does_not_stop_the_batch() {
    let d = tempfile::tempdir().unwrap();
    let a = wav(d.path(), "a.wav", 1);
    let bad = d.path().join("bad.wav");
    std::fs::write(&bad, b"not audio").unwrap();
    let c = wav(d.path(), "c.wav", 1);
    let out = d.path().join("out");
    std::fs::create_dir(&out).unwrap();
    let inputs = [a, bad, c];
    let job = BatchJob {
        inputs: &inputs,
        dir: &out,
        format: Format::Wav16,
        template: DEFAULT_TEMPLATE,
        settings: Settings::default(),
        per_input: &[],
        jobs: 2,
        overwrite: false,
    };
    let count = AtomicUsize::new(0);
    let res = batch(&job, &AtomicBool::new(false), &|_, _| {
        count.fetch_add(1, Ordering::Relaxed);
    });
    assert_eq!(count.load(Ordering::Relaxed), 3);
    assert!(matches!(res[0], BatchResult::Done(_)), "{res:?}");
    assert!(matches!(res[2], BatchResult::Done(_)), "{res:?}");
    assert!(matches!(res[1], BatchResult::Failed(_)), "{res:?}");
    assert!(out.join("a-100.wav").exists() && out.join("c-100.wav").exists());
    // Cancelled before it starts: nothing runs.
    let res = batch(&job, &AtomicBool::new(true), &|_, _| {});
    assert!(res.iter().all(|r| *r == BatchResult::Cancelled));
}

#[test]
fn decoding_reports_before_rendering_and_cancel_joins_it() {
    let d = tempfile::tempdir().unwrap();
    let song = wav(d.path(), "long.wav", 300);
    let out = d.path().join("o.wav");
    let mut r = Running::start(request(song.clone(), out.clone()));
    let end = Instant::now() + Duration::from_secs(30);
    let mut first = None;
    while first.is_none() {
        assert!(Instant::now() < end);
        first = r.poll().into_iter().next();
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(matches!(first, Some(Update::Decoding(_))), "{first:?}");
    // Cancel straight away: whichever phase it is in, it ends as Cancelled or Done, never hangs.
    r.cancel();
    let last = finish(&mut r).pop();
    assert!(
        matches!(last, Some(Update::Cancelled | Update::Done(_))),
        "{last:?}"
    );
}

/// The nice value of the calling thread (Linux: field 19 of `/proc/thread-self/stat`).
#[cfg(target_os = "linux")]
fn nice() -> i32 {
    let st = std::fs::read_to_string("/proc/thread-self/stat").unwrap();
    let rest: Vec<&str> = st.rsplit(") ").next().unwrap().split(' ').collect();
    rest[16].parse().unwrap()
}

/// EXP-040 AC3: export threads run below playback, and so do the threads they start
/// (the decode helper), while the thread that started the export keeps its priority.
#[cfg(target_os = "linux")]
#[test]
fn export_threads_run_at_a_lower_priority() {
    let before = nice();
    let (export, helper) = std::thread::spawn(|| {
        lower_priority();
        (nice(), std::thread::spawn(nice).join().unwrap())
    })
    .join()
    .unwrap();
    assert_eq!(nice(), before, "the caller keeps its priority");
    // Already at or below EXPORT_NICE (a niced test run): unchanged, never raised.
    assert_eq!(export, before.max(EXPORT_NICE));
    assert_eq!(helper, export, "threads the export starts inherit it");
}

fn frames_of(p: &Path) -> (u32, u32) {
    let r = hound::WavReader::open(p).unwrap();
    (r.spec().sample_rate, r.duration())
}

#[test]
fn spec_exp_030_ac4_each_input_has_its_own_settings() {
    let d = tempfile::tempdir().unwrap();
    let inputs = [wav(d.path(), "a.wav", 1), wav(d.path(), "b.wav", 1)];
    let out = d.path().join("out");
    std::fs::create_dir(&out).unwrap();
    let per = [Settings::default(), slow()];
    let job = BatchJob {
        inputs: &inputs,
        dir: &out,
        format: Format::Wav16,
        template: DEFAULT_TEMPLATE,
        settings: Settings::default(),
        per_input: &per,
        jobs: 2,
        overwrite: false,
    };
    let res = batch(&job, &AtomicBool::new(false), &|_, _| {});
    assert!(
        res.iter().all(|r| matches!(r, BatchResult::Done(_))),
        "{res:?}"
    );
    let (_, a) = frames_of(&out.join("a-100.wav"));
    let (_, b) = frames_of(&out.join("b-50.wav"));
    assert!(a.abs_diff(8000) < 400 && b.abs_diff(16000) < 800, "{a} {b}");
}

#[test]
fn spec_exp_003_ac4_the_output_rate_can_be_chosen() {
    let d = tempfile::tempdir().unwrap();
    let out = d.path().join("o.wav");
    let mut req = request(wav(d.path(), "a.wav", 1), out.clone());
    req.settings.out_rate = Some(48_000);
    let mut r = Running::start(req);
    let ups = finish(&mut r);
    assert!(matches!(ups.last(), Some(Update::Done(_))), "{ups:?}");
    let (rate, n) = frames_of(&out);
    assert_eq!(rate, 48_000);
    assert!(n.abs_diff(48_000) < 2400, "{n}");
}

fn read_f32(p: &Path) -> Vec<f32> {
    hound::WavReader::open(p)
        .unwrap()
        .into_samples::<f32>()
        .map(Result::unwrap)
        .collect()
}

#[test]
fn a_stem_export_equals_a_render_of_the_other_stems() {
    // M5-09b, SPEC-DSP-041 AC6: three stems, one muted, speed 75 %, EQ.
    let d = tempfile::tempdir().unwrap();
    let song = wav(d.path(), "a.wav", 2);
    let tone = |k: usize| -> Vec<f32> {
        (0..16_000)
            .map(|i| 0.2 * ((i / 2) as f32 * 0.05 * (k + 1) as f32).sin())
            .collect()
    };
    let t: Vec<Vec<f32>> = (0..3).map(tone).collect();
    let refs: Vec<&[f32]> = t.iter().map(Vec::as_slice).collect();
    let all = StemPcm::from_f32(&refs, 8000, 2).unwrap();
    let two = StemPcm::from_f32(&[refs[0], refs[2]], 8000, 2).unwrap();
    let mut settings = Settings {
        speed: Speed::from_percent(75.0).value,
        ..Settings::default()
    };
    settings.effects.eq_bands[3] = 4.0;
    let mut levels = vec![StemLevel::default(); 3];
    levels[1].mute = true;

    let out = d.path().join("stems.wav");
    let mut req = request(song.clone(), out.clone());
    (req.settings, req.format) = (settings, Format::Wav32f);
    req.stems = Some((all, levels));
    let mut r = Running::start(req);
    let ups = finish(&mut r);
    assert_eq!(ups.last(), Some(&Update::Done(out.clone())), "{ups:?}");

    let want = d.path().join("want.wav");
    let pcm = mix_stems(&two, &[]).unwrap();
    export(
        &ExportJob {
            pcm: &pcm,
            input_path: None,
            output: &want,
            settings,
            format: Format::Wav32f,
            dither: Dither::Tpdf,
            tags: None,
            overwrite: false,
        },
        &AtomicBool::new(false),
        &mut |_| {},
    )
    .unwrap();
    let (a, b) = (read_f32(&out), read_f32(&want));
    assert_eq!(a.len(), b.len());
    assert!(a.iter().any(|x| x.abs() > 0.01));
    let peak = a
        .iter()
        .zip(&b)
        .map(|(x, y)| (x - y).abs())
        .fold(0.0, f32::max);
    assert!(peak < 10f32.powf(-90.0 / 20.0), "difference {peak}");
}

#[test]
fn a_cancelled_stem_mix_returns_cancelled() {
    // M5-20 (G8): the stem-export mix checks cancel per block.
    let t: Vec<f32> = (0..16_000).map(|i| (i % 80) as f32 / 800.0).collect();
    let pcm = StemPcm::from_f32(&[&t, &t], 8000, 2).unwrap();
    let cancel = AtomicBool::new(true);
    let r = crate::stems::mix_stems_cancellable(&pcm, &[], &cancel);
    assert!(matches!(r, Err(RenderError::Cancelled)));
    let ok = crate::stems::mix_stems_cancellable(&pcm, &[], &AtomicBool::new(false));
    assert!(ok.is_ok());
}
