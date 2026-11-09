// SPDX-License-Identifier: GPL-3.0-or-later
//! Interactive prototype. Runs for `SECS` seconds (default 8), zooming automatically from
//! the whole song to 200 ms while the playhead moves, then closes itself and prints frame
//! timings. Scroll zooms, right-drag pans, left-drag makes a loop, handles drag.

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui_waveform::peaks::{Pcm, Pyramid, Source, Synth, build_progressively};
use egui_waveform::widget::{FakeClock, WaveformState, waveform};

struct App {
    src: Arc<Pcm>,
    py: Arc<Pyramid>,
    st: WaveformState,
    clock: FakeClock,
    started: Instant,
    run_for: Duration,
    last: Option<Instant>,
    intervals: Vec<f64>,
    ui_ms: Vec<f64>,
    cpu: Vec<f64>,
    adapter: String,
    auto: bool,
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let t0 = Instant::now();
        if let Some(l) = self.last {
            self.intervals.push((t0 - l).as_secs_f64() * 1e3);
        }
        self.last = Some(t0);
        if let Some(c) = frame.info().cpu_usage {
            self.cpu.push(c as f64 * 1e3);
        }
        let el = self.started.elapsed();
        if self.auto {
            // Exponential zoom from 600 s to 0.2 s over the first 75 % of the run.
            let k = (el.as_secs_f64() / (self.run_for.as_secs_f64() * 0.75)).min(1.0);
            let len = 600.0 * (0.2f64 / 600.0).powf(k);
            self.st.view_len = len;
            let ph = self.st.playhead;
            self.st.view_start = ph - len * 0.5;
            self.st.clamp_view();
            if self.st.loop_ab.is_none() && el > Duration::from_secs(1) {
                self.st.loop_ab = Some((30.0, 30.0 + 1.5));
            }
        }
        self.st.playhead = 29.0 + self.clock.position(None, self.st.duration());
        egui::CentralPanel::default().show(ui, |ui| {
            ui.label(format!(
                "{} | view {:.3} s | peaks {:.0}% | {}",
                self.adapter,
                self.st.view_len,
                100.0 * self.py.valid_frames() as f64 / self.src.frames() as f64,
                if self.auto {
                    "auto-zoom (click to take over)"
                } else {
                    "manual"
                }
            ));
            let r = ui.interact(
                ui.max_rect(),
                ui.scope_id().with("bg"),
                egui::Sense::hover(),
            );
            if r.hovered() && ui.input(|i| i.pointer.any_pressed()) {
                self.auto = false;
            }
            waveform(ui, &mut self.st, &self.py, &*self.src, 360.0);
        });
        self.ui_ms.push(t0.elapsed().as_secs_f64() * 1e3);
        if el > self.run_for {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ui.ctx().request_repaint();
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let s = |mut v: Vec<f64>| {
            if v.is_empty() {
                return "n/a".to_string();
            }
            v.sort_by(f64::total_cmp);
            format!(
                "n={} mean {:.2} p50 {:.2} p99 {:.2} max {:.2} ms",
                v.len(),
                v.iter().sum::<f64>() / v.len() as f64,
                v[v.len() / 2],
                v[v.len() * 99 / 100],
                v[v.len() - 1]
            )
        };
        println!("adapter: {}", self.adapter);
        let late = self.intervals.iter().filter(|&&x| x > 20.0).count();
        println!(
            "frames later than 20 ms: {late} of {}",
            self.intervals.len()
        );
        println!("frame interval: {}", s(std::mem::take(&mut self.intervals)));
        println!("App::ui time:   {}", s(std::mem::take(&mut self.ui_ms)));
        println!(
            "eframe cpu_usage (whole frame incl. tessellate+paint submit): {}",
            s(std::mem::take(&mut self.cpu))
        );
    }
}

fn main() -> eframe::Result {
    let secs: f64 = std::env::var("SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(8.0);
    // "Decode" the whole song to RAM first (2-3 s, before the window opens), then build
    // peaks in the background while the window is already up, as the real app would.
    let synth = Synth::ten_minutes();
    let src = Arc::new(Pcm::render(&synth));
    let py = Arc::new(Pyramid::new(src.frames(), src.channels()));
    let (p2, s2) = (py.clone(), src.clone());
    std::thread::spawn(move || build_progressively(&p2, &*s2, 48_000));
    let opts = eframe::NativeOptions {
        renderer: eframe::Renderer::Wgpu,
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1920.0, 420.0])
            .with_title("waveform spike"),
        ..Default::default()
    };
    eframe::run_native(
        "waveform spike",
        opts,
        Box::new(move |cc| {
            let adapter = cc
                .wgpu_render_state
                .as_ref()
                .map(|r| {
                    let i = r.adapter.get_info();
                    format!("{} ({:?}, {:?})", i.name, i.backend, i.device_type)
                })
                .unwrap_or_else(|| "no wgpu".into());
            Ok(Box::new(App {
                src,
                py,
                st: WaveformState::new(synth.rate, synth.frames),
                clock: FakeClock::default(),
                started: Instant::now(),
                run_for: Duration::from_secs_f64(secs.min(10.0)),
                last: None,
                intervals: Vec::new(),
                ui_ms: Vec::new(),
                cpu: Vec::new(),
                adapter,
                auto: true,
            }))
        }),
    )
}
