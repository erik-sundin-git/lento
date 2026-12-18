// SPDX-License-Identifier: GPL-3.0-or-later
//! M5-11 AC4/AC5: the built-in ONNX backend. The real-model test is `#[ignore]` (needs
//! `LENTO_STEMS_MODEL=/path/to/htdemucs.onnx` and onnxruntime; not run in CI).

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use lento_stems::{OnnxSeparator, StemError, StemSeparator, default_library_path, model};

fn htdemucs() -> &'static lento_stems::ModelInfo {
    model("htdemucs").unwrap()
}

fn unavailable_message(r: Result<OnnxSeparator, StemError>) -> String {
    match r {
        Err(e @ StemError::Unavailable(_)) => e.to_string(),
        other => panic!("expected Unavailable, got {other:?}"),
    }
}

#[test]
fn missing_model_file_is_unavailable_not_a_panic() {
    let dir = tempfile::tempdir().unwrap();
    let msg = unavailable_message(OnnxSeparator::new(
        htdemucs(),
        &dir.path().join("htdemucs.onnx"),
    ));
    assert!(msg.starts_with("stem separation unavailable: "), "{msg}");
    assert!(msg.contains("htdemucs"), "{msg}");
}

#[test]
fn missing_onnxruntime_library_is_unavailable_not_a_panic() {
    let dir = tempfile::tempdir().unwrap();
    let model_path = dir.path().join("htdemucs.onnx");
    std::fs::write(&model_path, b"not a graph").unwrap();
    let lib = dir.path().join("no-such-libonnxruntime.so");
    let msg = unavailable_message(OnnxSeparator::with_library(
        &lib,
        htdemucs(),
        &model_path,
        1,
    ));
    assert!(
        msg.starts_with("stem separation unavailable: cannot load onnxruntime"),
        "{msg}"
    );
}

/// Generated 44.1 kHz stereo clip: bass, chord, lead and noise bursts.
fn clip(secs: f32) -> lento_decode::Pcm {
    clip_at(secs, 44100)
}

fn clip_at(secs: f32, rate: u32) -> lento_decode::Pcm {
    let n = (rate as f32 * secs) as usize;
    let tau = std::f32::consts::TAU;
    let mut seed = 12345u32;
    let mut out = Vec::with_capacity(2 * n);
    for i in 0..n {
        let t = i as f32 / rate as f32;
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = if (t * 4.0).fract() < 0.05 {
            0.15 * ((seed >> 8) as f32 / 8_388_608.0 - 1.0)
        } else {
            0.0
        };
        let bass = 0.3 * (tau * 55.0 * t).sin();
        let chord: f32 = [220.0f32, 277.2, 329.6]
            .iter()
            .map(|f| 0.06 * (tau * f * t).sin())
            .sum();
        let lead = 0.12 * (tau * (440.0 + 6.0 * (tau * 5.0 * t).sin()) * t).sin();
        out.push(bass + chord + lead + noise);
        out.push(bass + 0.8 * chord + 1.1 * lead + 0.8 * noise);
    }
    lento_decode::Pcm::from_interleaved(rate, 2, &out).unwrap()
}

fn real_separator() -> OnnxSeparator {
    let path = std::env::var("LENTO_STEMS_MODEL").expect("set LENTO_STEMS_MODEL to htdemucs.onnx");
    eprintln!("onnxruntime: {}", default_library_path().display());
    OnnxSeparator::new(htdemucs(), Path::new(&path)).unwrap()
}

#[test]
#[ignore = "needs LENTO_STEMS_MODEL and onnxruntime"]
fn real_htdemucs_stems_sum_to_input() {
    for rate in [44_100, 48_000] {
        stems_sum_to_input_at(rate);
    }
}

fn stems_sum_to_input_at(rate: u32) {
    let mut sep = real_separator();
    let secs = 20.0;
    let pcm = clip_at(secs, rate);
    let last = std::cell::Cell::new(Instant::now());
    let max_gap = std::cell::Cell::new(Duration::ZERO);
    let t0 = Instant::now();
    let stems = sep
        .separate(
            &pcm,
            &|_| {
                max_gap.set(max_gap.get().max(last.get().elapsed()));
                last.set(Instant::now());
            },
            &AtomicBool::new(false),
        )
        .unwrap();
    let dt = t0.elapsed().as_secs_f32();
    eprintln!(
        "{:.1} s per audio minute, max progress gap {:?}",
        dt * 60.0 / secs,
        max_gap.get()
    );
    assert!(max_gap.get() < Duration::from_millis(1500));
    assert_eq!(stems.names(), sep.stem_names());
    assert_eq!(stems.iter().next().unwrap().pcm.sample_rate, rate);
    let input = pcm.to_interleaved();
    let (mut err, mut pow) = (0f64, 0f64);
    for (i, x) in input.iter().enumerate() {
        let s: f32 = stems.iter().map(|st| st.pcm.samples[i]).sum();
        err += f64::from(s - x).powi(2);
        pow += f64::from(*x).powi(2);
    }
    let residual_db = 10.0 * (err / pow).log10();
    eprintln!("residual {residual_db:.1} dB re input");
    assert!(residual_db < -15.0, "residual {residual_db:.1} dB");
    for st in &stems {
        assert_eq!(st.pcm.samples.len(), input.len());
        let rms = (st.pcm.samples.iter().map(|v| v * v).sum::<f32>() / input.len() as f32).sqrt();
        eprintln!("{}: rms {:.1} dBFS", st.name, 20.0 * rms.max(1e-10).log10());
        assert!(rms < 1.0);
    }
}

#[test]
#[ignore = "needs LENTO_STEMS_MODEL and onnxruntime"]
fn real_htdemucs_cancel_within_one_second() {
    let mut sep = real_separator();
    let pcm = clip(30.0);
    let cancel = AtomicBool::new(false);
    let cancelled_at = std::sync::OnceLock::new();
    let (r, ended) = std::thread::scope(|s| {
        s.spawn(|| {
            std::thread::sleep(Duration::from_secs(2));
            cancel.store(true, Ordering::Relaxed);
            let _ = cancelled_at.set(Instant::now());
        });
        let r = sep.separate(&pcm, &|_| {}, &cancel);
        (r, Instant::now())
    });
    assert!(matches!(r, Err(StemError::Cancelled)), "{:?}", r.err());
    let latency = ended - *cancelled_at.get().unwrap();
    eprintln!("cancel latency {latency:?}");
    // Measured 10–21 ms on a 4-core laptop (M7-12, 2026-12-18); the bound leaves room for slow CI.
    assert!(latency < Duration::from_millis(250), "{latency:?}");
}
