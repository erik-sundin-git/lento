// SPDX-License-Identifier: GPL-3.0-or-later
//! Throwaway spike: separate a generated clip into stems with an HTDemucs ONNX graph.
//! Usage: stems-ort <model.onnx> <out_dir> [threads] [seconds]
//! Needs ORT_DYLIB_PATH=/path/to/libonnxruntime.so (load-dynamic).
use ort::{session::Session, value::Tensor};
use std::{io::Write, time::Instant};

const SR: usize = 44100;
const OVERLAP: f32 = 0.25; // demucs default
const NAMES: [&str; 4] = ["drums", "bass", "other", "vocals"];

/// Deterministic music-like test signal: bass line, chords, vibrato lead, noisy "drums".
fn generate(secs: usize) -> [Vec<f32>; 2] {
    let n = secs * SR;
    let mut seed = 12345u32;
    let mut rnd = move || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as f32 / 8388608.0 - 1.0
    };
    let tau = std::f32::consts::TAU;
    let (mut l, mut r) = (vec![0f32; n], vec![0f32; n]);
    for i in 0..n {
        let t = i as f32 / SR as f32;
        let beat = (t * 2.0).fract(); // 120 bpm
        let note = [55.0, 55.0, 65.4, 73.4][((t * 2.0) as usize / 4) % 4];
        let bass = 0.3 * (tau * note * t).sin() * (1.0 - beat * 0.5);
        let chord: f32 = [220.0f32, 277.2, 329.6].iter().map(|f| 0.06 * (tau * f * t).sin()).sum();
        let vib = 440.0 + 6.0 * (tau * 5.0 * t).sin();
        let lead = 0.12 * (tau * vib * t).sin() * if t.fract() < 0.7 { 1.0 } else { 0.0 };
        let kick = if beat < 0.1 { 0.5 * (tau * 60.0 * beat).sin() * (1.0 - beat * 10.0) } else { 0.0 };
        let hat = if (t * 4.0).fract() < 0.05 { 0.15 * rnd() } else { 0.0 };
        l[i] = bass + chord + lead + kick + hat;
        r[i] = bass + 0.8 * chord + 1.1 * lead + kick + 0.8 * hat;
    }
    [l, r]
}

fn write_wav(path: &str, ch: &[Vec<f32>; 2]) {
    let n = ch[0].len();
    let mut f = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let data = (n * 4) as u32;
    f.write_all(b"RIFF").unwrap();
    f.write_all(&(36 + data).to_le_bytes()).unwrap();
    f.write_all(b"WAVEfmt ").unwrap();
    f.write_all(&16u32.to_le_bytes()).unwrap();
    f.write_all(&1u16.to_le_bytes()).unwrap(); // PCM
    f.write_all(&2u16.to_le_bytes()).unwrap(); // channels
    f.write_all(&(SR as u32).to_le_bytes()).unwrap();
    f.write_all(&(SR as u32 * 4).to_le_bytes()).unwrap();
    f.write_all(&4u16.to_le_bytes()).unwrap(); // block align
    f.write_all(&16u16.to_le_bytes()).unwrap(); // bits
    f.write_all(b"data").unwrap();
    f.write_all(&data.to_le_bytes()).unwrap();
    for i in 0..n {
        for c in ch {
            f.write_all(&((c[i].clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()).unwrap();
        }
    }
}

fn rss_peak_mb() -> f64 {
    let s = std::fs::read_to_string("/proc/self/status").unwrap();
    let kb: f64 = s.lines().find(|l| l.starts_with("VmHWM")).unwrap().split_whitespace().nth(1).unwrap().parse().unwrap();
    kb / 1024.0
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let (model, out) = (&a[1], &a[2]);
    let threads: usize = a.get(3).map_or(0, |s| s.parse().unwrap());
    let secs: usize = a.get(4).map_or(30, |s| s.parse().unwrap());
    std::fs::create_dir_all(out).unwrap();

    let t_load = Instant::now();
    let dylib = std::env::var("ORT_DYLIB_PATH").expect("set ORT_DYLIB_PATH");
    let env = ort::init_from(dylib).unwrap().build().unwrap();
    println!("onnxruntime {}", ort::info());
    let mut b = Session::builder(&env).unwrap();
    if threads > 0 {
        b = b.with_intra_threads(threads).unwrap();
    }
    if std::env::var("STEMS_LOWMEM").is_ok() {
        // Try to cut peak RSS: no memory-pattern pre-planning, basic graph optimisations only.
        b = b.with_memory_pattern(false).unwrap();
        b = b.with_optimization_level(ort::session::builder::GraphOptimizationLevel::Level1).unwrap();
    }
    let mut sess = b.commit_from_file(model).unwrap();
    let in_name = sess.inputs()[0].name().to_string();
    let out_name = sess.outputs()[0].name().to_string();
    println!(
        "inputs {:?}\noutputs {:?}",
        sess.inputs().iter().map(|i| (i.name(), i.dtype())).collect::<Vec<_>>(),
        sess.outputs().iter().map(|o| (o.name(), o.dtype())).collect::<Vec<_>>()
    );
    // The graphs have a dynamic length axis, but htdemucs is trained on 7.8 s segments.
    let seg: usize = 343_980;
    println!(
        "load {:.2}s, segment {seg} samples ({:.2}s), threads {threads} (0 = ort default)",
        t_load.elapsed().as_secs_f32(),
        seg as f32 / SR as f32
    );

    let mix = generate(secs);
    write_wav(&format!("{out}/mix.wav"), &mix);
    let n = mix[0].len();

    // Demucs CLI normalisation: (x - mean(mono)) / std(mono) over the whole track.
    let mono: Vec<f32> = (0..n).map(|i| 0.5 * (mix[0][i] + mix[1][i])).collect();
    let mean = mono.iter().sum::<f32>() / n as f32;
    let std = (mono.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / (n - 1) as f32).sqrt().max(1e-8);

    // Triangular weight as in demucs.apply: arange(1..=S/2), arange(S-S/2..=1), / max.
    let w: Vec<f32> = (0..seg).map(|i| if i < seg / 2 { (i + 1) as f32 } else { (seg - i) as f32 }).collect();
    let wmax = w.iter().copied().fold(0.0, f32::max);
    let w: Vec<f32> = w.iter().map(|x| x / wmax).collect();

    let stride = ((1.0 - OVERLAP) * seg as f32) as usize;
    let nseg = (n.saturating_sub(seg) + stride - 1) / stride + 1;
    let mut acc: Vec<[Vec<f32>; 2]> = (0..4).map(|_| [vec![0f32; n], vec![0f32; n]]).collect();
    let mut wsum = vec![0f32; n];

    let t0 = Instant::now();
    for s in 0..nseg {
        let start = s * stride;
        let len = (n - start).min(seg);
        let mut buf = vec![0f32; 2 * seg];
        for c in 0..2 {
            for i in 0..len {
                buf[c * seg + i] = (mix[c][start + i] - mean) / std;
            }
        }
        let input = Tensor::from_array(([1usize, 2, seg], buf)).unwrap();
        let outs = sess.run(ort::inputs![in_name.as_str() => input]).unwrap();
        let (shape, data) = outs[out_name.as_str()].try_extract_tensor::<f32>().unwrap();
        assert_eq!(&shape[..], &[1, 4, 2, seg as i64], "output shape");
        for k in 0..4 {
            for c in 0..2 {
                let base = (k * 2 + c) * seg;
                for i in 0..len {
                    acc[k][c][start + i] += data[base + i] * w[i];
                }
            }
        }
        for i in 0..len {
            wsum[start + i] += w[i];
        }
        eprintln!("segment {}/{nseg} at {:.1}s", s + 1, t0.elapsed().as_secs_f32());
    }
    let dt = t0.elapsed().as_secs_f32();
    for k in 0..4 {
        for c in 0..2 {
            for i in 0..n {
                acc[k][c][i] = acc[k][c][i] / wsum[i] * std + mean;
            }
        }
    }
    // Residual of (sum of stems) vs input, in dB relative to the input power.
    let (mut pe, mut pi) = (0f64, 0f64);
    for c in 0..2 {
        for i in 0..n {
            let s: f32 = (0..4).map(|k| acc[k][c][i]).sum();
            pe += ((s - mix[c][i]) as f64).powi(2);
            pi += (mix[c][i] as f64).powi(2);
        }
    }
    for k in 0..4 {
        let p: f64 = acc[k].iter().flatten().map(|x| (*x as f64).powi(2)).sum::<f64>() / (2 * n) as f64;
        println!("stem {:7} rms {:.1} dBFS", NAMES[k], 10.0 * p.max(1e-20).log10());
        write_wav(&format!("{out}/{}.wav", NAMES[k]), &acc[k]);
    }
    println!("residual {:.1} dB re input", 10.0 * (pe / pi).log10());
    println!(
        "segments {nseg}, compute {dt:.1}s for {secs}s audio => {:.1} s per audio minute, RTF {:.2}",
        dt * 60.0 / secs as f32,
        dt / secs as f32
    );
    println!("peak RSS {:.0} MB", rss_peak_mb());
}
