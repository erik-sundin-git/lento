// SPDX-License-Identifier: GPL-3.0-or-later
//! M0 spike 3: probe cpal output on the local sound server.
//!
//! Usage: `cpal-pipewire <host> <mode> [args]`
//! - host: alsa | pulseaudio | pipewire | jack
//! - mode:
//!   - `enum`: hosts, devices, supported configs, default config
//!   - `buf <frames|0> [secs]`: open the default output with a fixed (or default) buffer
//!     and play silence; report callback sizes, period and timestamp deltas
//!   - `heavy <frames> <load%> [secs]`: like `buf`, but busy-wait load% of the period
//!     inside the callback (and spike to 150% every 50th callback); count xruns
//!   - `watch <secs>`: play silence on the default device and print every stream error
//!     (used for the device-change / disappear tests, driven from the shell)
//!
//! Audio is silence by default. `TONE_DBFS=-40` plays a 440 Hz tone at that level (clamped
//! to at most -40 dBFS).

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, ErrorKind, HostId, OutputCallbackInfo, StreamConfig};

fn host_id(name: &str) -> HostId {
    match name {
        "alsa" => HostId::Alsa,
        #[cfg(feature = "pulseaudio")]
        "pulseaudio" => HostId::PulseAudio,
        #[cfg(feature = "pipewire")]
        "pipewire" => HostId::PipeWire,
        #[cfg(feature = "jack")]
        "jack" => HostId::Jack,
        other => panic!("host {other} not compiled in"),
    }
}

#[derive(Clone, Copy, Default)]
struct Rec {
    frames: u32,
    cb_ns: u128,
    play_ns: u128,
    wall: Option<Instant>,
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let host_name = args.get(1).map(String::as_str).unwrap_or("alsa");
    let mode = args.get(2).map(String::as_str).unwrap_or("enum");
    println!("compiled hosts: {:?}", cpal::available_hosts());
    let host = match cpal::host_from_id(host_id(host_name)) {
        Ok(h) => h,
        Err(e) => {
            println!("host {host_name} unavailable: {e} ({:?})", e.kind());
            return;
        }
    };
    match mode {
        "enum" => enumerate(&host),
        "buf" => {
            let frames: u32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(0);
            let secs: f64 = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(1.0);
            run(&host, frames, 0, secs);
        }
        "heavy" => {
            let frames: u32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(512);
            let load: u32 = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(80);
            let secs: f64 = args.get(5).and_then(|s| s.parse().ok()).unwrap_or(2.0);
            run(&host, frames, load, secs);
        }
        "watch" => {
            let secs: f64 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(10.0);
            run(&host, 0, 0, secs);
        }
        m => panic!("unknown mode {m}"),
    }
}

fn enumerate(host: &cpal::Host) {
    println!("host: {:?}", host.id());
    let def = host.default_output_device();
    println!(
        "default output: {:?}",
        def.as_ref().map(|d| d.id().map(|i| i.to_string()))
    );
    for dev in host.output_devices().expect("devices") {
        let id = dev.id().map(|i| i.to_string()).unwrap_or_default();
        let desc = dev.description().map(|d| d.to_string()).unwrap_or_default();
        println!("- device {id} [{desc}]");
        match dev.supported_output_configs() {
            Ok(cfgs) => {
                for c in cfgs {
                    println!(
                        "    ch={} rate={}..{} fmt={:?} buf={:?}",
                        c.channels(),
                        c.min_sample_rate(),
                        c.max_sample_rate(),
                        c.sample_format(),
                        c.buffer_size()
                    );
                }
            }
            Err(e) => println!("    configs error: {e}"),
        }
        match dev.default_output_config() {
            Ok(c) => println!("    default: {c:?}"),
            Err(e) => println!("    default error: {e}"),
        }
    }
}

fn run(host: &cpal::Host, frames: u32, load_pct: u32, secs: f64) {
    let dev = match std::env::var("DEVICE") {
        Ok(id) => host
            .device_by_id(&id.parse().expect("device id"))
            .expect("device by id"),
        Err(_) => host.default_output_device().expect("default output"),
    };
    let def = dev.default_output_config().expect("default config");
    let mut cfg: StreamConfig = def.config();
    if frames > 0 {
        cfg.buffer_size = BufferSize::Fixed(frames);
    }
    println!(
        "device {} cfg {cfg:?} fmt {:?}",
        dev.id().map(|i| i.to_string()).unwrap_or_default(),
        def.sample_format()
    );
    let ch = cfg.channels as usize;
    let rate = cfg.sample_rate as f64;

    let recs: Arc<Mutex<Vec<Rec>>> = Arc::new(Mutex::new(Vec::with_capacity(1 << 16)));
    let xruns = Arc::new(AtomicU32::new(0));
    let errors = Arc::new(Mutex::new(Vec::<String>::new()));
    let max_cb_ns = Arc::new(AtomicU64::new(0));

    let tone_db: f32 = std::env::var("TONE_DBFS")
        .ok()
        .and_then(|s| s.parse().ok())
        .map(|d: f32| d.min(-40.0))
        .unwrap_or(f32::NEG_INFINITY);
    let amp = 10f32.powf(tone_db / 20.0);
    let mut phase = 0f32;
    let step = 440.0 * std::f32::consts::TAU / rate as f32;

    let r2 = recs.clone();
    let m2 = max_cb_ns.clone();
    let mut n_cb: u64 = 0;
    let data_cb = move |data: &mut [f32], info: &OutputCallbackInfo| {
        let t0 = Instant::now();
        let n = data.len() / ch;
        for f in data.chunks_mut(ch) {
            let v = amp * phase.sin();
            phase = (phase + step) % std::f32::consts::TAU;
            f.fill(v);
        }
        if load_pct > 0 {
            n_cb += 1;
            let mut pct = load_pct as f64;
            if n_cb % 50 == 0 {
                pct = 150.0;
            }
            let budget = Duration::from_secs_f64(n as f64 / rate * pct / 100.0);
            while t0.elapsed() < budget {
                std::hint::spin_loop();
            }
        }
        let ts = info.timestamp();
        if let Ok(mut v) = r2.try_lock() {
            if v.len() < v.capacity() {
                v.push(Rec {
                    frames: n as u32,
                    cb_ns: ts.callback.as_nanos(),
                    play_ns: ts.playback.as_nanos(),
                    wall: Some(t0),
                });
            }
        }
        m2.fetch_max(t0.elapsed().as_nanos() as u64, Ordering::Relaxed);
    };
    let x2 = xruns.clone();
    let e2 = errors.clone();
    let start = Instant::now();
    let err_cb = move |e: cpal::Error| {
        if e.kind() == ErrorKind::Xrun {
            x2.fetch_add(1, Ordering::Relaxed);
        }
        let s = format!(
            "[{:7.3}s] {:?}: {e}",
            start.elapsed().as_secs_f64(),
            e.kind()
        );
        eprintln!("{s}");
        if let Ok(mut v) = e2.lock() {
            v.push(s);
        }
    };
    let stream = match dev.build_output_stream(cfg, data_cb, err_cb, None) {
        Ok(s) => s,
        Err(e) => {
            println!("build failed: {e} ({:?})", e.kind());
            return;
        }
    };
    let t_open = Instant::now();
    stream.play().expect("play");
    println!("stream.buffer_size() = {:?}", stream.buffer_size());
    let now0 = stream.now();
    let wall0 = Instant::now();
    std::thread::sleep(Duration::from_secs_f64(secs));
    let now1 = stream.now();
    let wall1 = Instant::now();
    drop(stream);
    println!(
        "stream.now() advanced {:.3} ms over {:.3} ms wall",
        now1.duration_since(now0).as_secs_f64() * 1e3,
        (wall1 - wall0).as_secs_f64() * 1e3
    );

    let v = recs.lock().expect("recs").clone();
    report(&v, rate, t_open);
    println!(
        "max callback time {:.3} ms, xrun errors {}, all errors {}",
        max_cb_ns.load(Ordering::Relaxed) as f64 / 1e6,
        xruns.load(Ordering::Relaxed),
        errors.lock().map(|e| e.len()).unwrap_or(0)
    );
}

fn stats(xs: &mut [f64]) -> String {
    if xs.is_empty() {
        return "n/a".into();
    }
    xs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mean = xs.iter().sum::<f64>() / xs.len() as f64;
    format!(
        "min {:.2} p50 {:.2} mean {:.2} p99 {:.2} max {:.2}",
        xs[0],
        xs[xs.len() / 2],
        mean,
        xs[(xs.len() * 99 / 100).min(xs.len() - 1)],
        xs[xs.len() - 1]
    )
}

fn report(v: &[Rec], rate: f64, t_open: Instant) {
    println!("callbacks: {}", v.len());
    if v.is_empty() {
        return;
    }
    if std::env::var_os("TIMELINE").is_some() {
        // Per-500 ms buckets of wall time since play(): callbacks, frames, mean latency.
        let mut b: Vec<(u32, u64, f64)> = Vec::new();
        for r in v {
            let Some(w) = r.wall else { continue };
            let i = ((w - t_open).as_secs_f64() / 0.5) as usize;
            if b.len() <= i {
                b.resize(i + 1, (0, 0, 0.0));
            }
            b[i].0 += 1;
            b[i].1 += r.frames as u64;
            b[i].2 += (r.play_ns as f64 - r.cb_ns as f64) / 1e6;
        }
        for (i, (n, f, l)) in b.iter().enumerate() {
            let lat = if *n > 0 { l / *n as f64 } else { f64::NAN };
            println!(
                "  t={:4.1}s cbs={n:4} frames={f:6} lat={lat:7.2} ms",
                i as f64 * 0.5
            );
        }
    }
    let mut sizes: Vec<u32> = v.iter().map(|r| r.frames).collect();
    sizes.sort_unstable();
    sizes.dedup();
    println!("distinct frames/callback: {sizes:?}");
    if let Some(w) = v[0].wall {
        println!(
            "first callback {:.2} ms after play()",
            (w - t_open).as_secs_f64() * 1e3
        );
    }
    let mut lat: Vec<f64> = v
        .iter()
        .map(|r| (r.play_ns as f64 - r.cb_ns as f64) / 1e6)
        .collect();
    println!("playback - callback (ms): {}", stats(&mut lat));
    let steady: Vec<&Rec> = v.iter().skip(v.len() / 4).collect();
    let mut lat2: Vec<f64> = steady
        .iter()
        .map(|r| (r.play_ns as f64 - r.cb_ns as f64) / 1e6)
        .collect();
    println!("  (steady state, last 75%): {}", stats(&mut lat2));
    let mut per: Vec<f64> = v
        .windows(2)
        .map(|w| (w[1].cb_ns as f64 - w[0].cb_ns as f64) / 1e6)
        .collect();
    println!("callback interval by timestamp (ms): {}", stats(&mut per));
    let mut wall: Vec<f64> = v
        .windows(2)
        .filter_map(|w| Some((w[1].wall? - w[0].wall?).as_secs_f64() * 1e3))
        .collect();
    println!("callback interval by wall clock (ms): {}", stats(&mut wall));
    let total_frames: u64 = v.iter().map(|r| r.frames as u64).sum();
    let span = (v[v.len() - 1].cb_ns - v[0].cb_ns) as f64 / 1e9;
    println!(
        "frames consumed {} over {:.3} s of callback clock => {:.1} Hz",
        total_frames,
        span,
        (total_frames - v[v.len() - 1].frames as u64) as f64 / span
    );
    let h = v.len() / 2;
    let f2: u64 = v[h..v.len() - 1].iter().map(|r| r.frames as u64).sum();
    let sp2 = (v[v.len() - 1].cb_ns - v[h].cb_ns) as f64 / 1e9;
    println!(
        "steady-state consumption (2nd half): {:.1} Hz (nominal {rate})",
        f2 as f64 / sp2
    );
    // Playback-instant continuity: consecutive playback instants should advance by the
    // previous buffer's duration if the latency estimate is stable.
    let mut drift: Vec<f64> = v
        .windows(2)
        .map(|w| {
            let dt = (w[1].play_ns as f64 - w[0].play_ns as f64) / 1e6;
            dt - w[0].frames as f64 / rate * 1e3
        })
        .collect();
    println!(
        "playback-instant step minus buffer duration (ms): {}",
        stats(&mut drift)
    );
}
