// SPDX-License-Identifier: GPL-3.0-or-later
//! Headless measurements: pyramid build time and memory, column query time, and the CPU
//! cost per frame of building and tessellating the waveform shapes at 1920 px.

use std::sync::Arc;
use std::time::Instant;

use egui_waveform::peaks::{Pcm, Pyramid, Source, Synth, build_progressively};
use egui_waveform::widget::{DrawMode, WaveformState, waveform};

fn stats(mut v: Vec<f64>) -> String {
    v.sort_by(f64::total_cmp);
    let mean = v.iter().sum::<f64>() / v.len() as f64;
    format!(
        "mean {:6.3} p50 {:6.3} p99 {:6.3} max {:6.3} ms",
        mean,
        v[v.len() / 2],
        v[v.len() * 99 / 100],
        v[v.len() - 1]
    )
}

fn main() {
    let src = Synth::ten_minutes();
    let py = Arc::new(Pyramid::new(src.frames(), src.channels()));
    println!(
        "song: {} frames ({} s) x {} ch @ {} Hz; pyramid {} levels, {:.2} MB",
        src.frames,
        src.frames / src.rate as u64,
        src.channels(),
        src.rate,
        py.levels(),
        py.bytes() as f64 / 1e6
    );

    // Signal generation alone (what a decoder would cost here), to subtract.
    let t = Instant::now();
    let mut acc = 0f32;
    for f in 0..src.frames {
        acc += src.sample(0, f) + src.sample(1, f);
    }
    let gen_s = t.elapsed().as_secs_f64();
    println!("synth generation only: {gen_s:.3} s (checksum {acc:.1})");

    // Build in a background thread, as the app does, while "the GUI" polls progress.
    let (p2, s2) = (py.clone(), src);
    let t = Instant::now();
    let h = std::thread::spawn(move || build_progressively(&p2, &s2, 48_000));
    let mut first_ms = None;
    while !h.is_finished() {
        if first_ms.is_none() && py.valid_frames() > 0 {
            first_ms = Some(t.elapsed().as_secs_f64() * 1e3);
        }
        std::thread::sleep(std::time::Duration::from_micros(200));
    }
    h.join().expect("builder");
    let total = t.elapsed().as_secs_f64();
    println!(
        "pyramid build (incl. synth): {total:.3} s => peak folding ~{:.3} s; first chunk visible after {:.1} ms",
        total - gen_s,
        first_ms.unwrap_or(f64::NAN)
    );

    // The app keeps the decoded song in RAM; the deep-zoom (raw PCM) path reads from it.
    let t = Instant::now();
    let pcm = Pcm::render(&src);
    println!(
        "in-memory PCM: {:.0} MB f32 (rendered in {:.2} s)",
        (pcm.data.len() * 4) as f64 / 1e6,
        t.elapsed().as_secs_f64()
    );
    let src_dyn: &dyn Source = &pcm;
    let py2 = Pyramid::new(pcm.frames(), 2);
    let t = Instant::now();
    build_progressively(&py2, &pcm, 48_000);
    println!(
        "pyramid build from in-memory PCM (1 s chunks, 1 thread): {:.1} ms",
        t.elapsed().as_secs_f64() * 1e3
    );

    let zooms: &[(&str, f64)] = &[
        ("full 600 s", 600.0),
        ("60 s", 60.0),
        ("10 s", 10.0),
        ("1 s", 1.0),
        ("200 ms", 0.2),
        ("20 ms", 0.02),
    ];

    // Column query alone, 1920 columns, both channels.
    let mut cols = vec![None; 1920];
    for &(name, len) in zooms {
        let mut v = Vec::new();
        for i in 0..200 {
            let start = (37.0 + i as f64 * 0.013) * src.rate as f64;
            let t = Instant::now();
            for ch in 0..2 {
                py.columns(src_dyn, ch, start, start + len * src.rate as f64, &mut cols);
            }
            v.push(t.elapsed().as_secs_f64() * 1e3);
        }
        println!("columns() x2ch @1920 [{name:>10}]: {}", stats(v));
    }

    // Full egui frame, headless: ctx.run (widget builds shapes) + tessellate.
    for mode in [DrawMode::Mesh, DrawMode::Segments] {
        for &(name, len) in zooms {
            let ctx = egui::Context::default();
            let mut st = WaveformState::new(src.rate, src.frames);
            st.mode = mode;
            st.view_len = len;
            st.view_start = if len >= 600.0 { 0.0 } else { 37.0 };
            st.loop_ab = Some((st.view_start + len * 0.3, st.view_start + len * 0.6));
            let (mut run_ms, mut tess_ms) = (Vec::new(), Vec::new());
            let mut verts = 0;
            for i in 0..300 {
                st.playhead = st.view_start + len * (i as f64 / 300.0);
                let input = egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1920.0, 400.0),
                    )),
                    time: Some(i as f64 / 60.0),
                    ..Default::default()
                };
                let t0 = Instant::now();
                let out = ctx.run_ui(input, |ui| {
                    egui::CentralPanel::default()
                        .frame(egui::Frame::NONE)
                        .show(ui, |ui| {
                            waveform(ui, &mut st, &py, src_dyn, 400.0);
                        });
                });
                let t1 = Instant::now();
                let prims = ctx.tessellate(out.shapes, out.pixels_per_point);
                let t2 = Instant::now();
                if i >= 20 {
                    run_ms.push((t1 - t0).as_secs_f64() * 1e3);
                    tess_ms.push((t2 - t1).as_secs_f64() * 1e3);
                }
                verts = prims
                    .iter()
                    .map(|p| match &p.primitive {
                        egui::epaint::Primitive::Mesh(m) => m.vertices.len(),
                        _ => 0,
                    })
                    .sum::<usize>();
            }
            println!(
                "{mode:?} [{name:>10}] build: {} | tessellate: {} | {verts} verts",
                stats(run_ms),
                stats(tess_ms)
            );
        }
    }
}
