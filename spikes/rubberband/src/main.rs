// SPDX-License-Identifier: GPL-3.0-or-later
//! M0 spike 1: measures Rubber Band R2 vs R3 through the safe wrapper.
//! Run: `nix develop -c cargo run --release` inside `spikes/rubberband`.
//! Prints markdown tables (see RESULTS.md for a captured run).

mod alloc_count;

use rustfft::{FftPlanner, num_complex::Complex};
use spike_rubberband::{Engine, Latency, MAX_CHANNELS, RubberBand, StretchConfig, Stretcher};
use std::f64::consts::PI;
use std::sync::atomic::Ordering;
use std::time::Instant;

const BLOCK: usize = 512;
const ENGINES: [Engine; 4] = [
    Engine::Faster,
    Engine::FasterMixed,
    Engine::Finer,
    Engine::FinerShort,
];
const SPEEDS: [f64; 6] = [0.25, 0.5, 0.75, 1.0, 1.5, 2.0];

// ---------------------------------------------------------------- signals

fn sine(sr: u32, secs: f64, f: f64, amp: f64) -> Vec<f32> {
    let n = (sr as f64 * secs) as usize;
    (0..n)
        .map(|i| (amp * (2.0 * PI * f * i as f64 / sr as f64).sin()) as f32)
        .collect()
}

/// Logarithmic chirp f0 -> f1 over the whole duration.
fn chirp(sr: u32, secs: f64, f0: f64, f1: f64, amp: f64) -> Vec<f32> {
    let n = (sr as f64 * secs) as usize;
    let k = (f1 / f0).ln() / secs;
    (0..n)
        .map(|i| {
            let t = i as f64 / sr as f64;
            let phase = 2.0 * PI * f0 * ((k * t).exp() - 1.0) / k;
            (amp * phase.sin()) as f32
        })
        .collect()
}

/// Single-sample clicks every `period` seconds.
fn clicks(sr: u32, secs: f64, period: f64, amp: f32) -> Vec<f32> {
    let n = (sr as f64 * secs) as usize;
    let mut v = vec![0.0; n];
    let step = (period * sr as f64) as usize;
    for i in (step / 2..n).step_by(step) {
        v[i] = amp;
    }
    v
}

fn mix(sr: u32, secs: f64) -> Vec<f32> {
    let s = sine(sr, secs, 440.0, 0.3);
    let c = chirp(sr, secs, 100.0, 8000.0, 0.3);
    let k = clicks(sr, secs, 0.5, 0.3);
    s.iter()
        .zip(&c)
        .zip(&k)
        .map(|((a, b), c)| a + b + c)
        .collect()
}

fn stereo(x: Vec<f32>) -> Vec<Vec<f32>> {
    vec![x.clone(), x]
}

// ---------------------------------------------------------------- runner

struct Run {
    out: Vec<Vec<f32>>,
    cpu_s: f64,
    block_ns: Vec<u64>,
    latency: Latency,
    /// allocations during the first second of output (includes warm-up)
    allocs_warmup: usize,
    /// allocations inside process/retrieve after the first second
    allocs_steady: usize,
    /// allocations inside set_time_ratio / set_pitch_scale calls
    allocs_param: usize,
    param_changes: usize,
}

fn thread_cpu() -> f64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: valid out-pointer.
    unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut ts) };
    ts.tv_sec as f64 + ts.tv_nsec as f64 * 1e-9
}

fn slices(buf: &[Vec<f32>], from: usize, n: usize) -> ([&[f32]; MAX_CHANNELS], usize) {
    let mut a: [&[f32]; MAX_CHANNELS] = [&[]; MAX_CHANNELS];
    for (s, c) in a.iter_mut().zip(buf) {
        *s = &c[from..from + n];
    }
    (a, buf.len())
}

/// Real-time-mode streaming run with a pull loop producing BLOCK-frame output blocks.
/// `params(input_pos)` returns (speed, pitch_scale) and is polled before every `process()`.
fn run_rt(
    engine: Engine,
    sr: u32,
    input: &[Vec<f32>],
    params: &dyn Fn(usize) -> (f64, f64),
    max_ratio: f64,
) -> Run {
    let ch = input.len();
    let len = input[0].len();
    let mut rb = RubberBand::new(StretchConfig {
        sample_rate: sr,
        channels: ch,
        max_block: BLOCK,
        engine,
        realtime: true,
    });
    let (mut speed, mut pitch) = params(0);
    rb.set_speed(speed);
    rb.set_pitch_scale(pitch);
    let latency = rb.latency();

    let cap = (len as f64 * max_ratio * 1.1) as usize + (1 << 16);
    let mut out: Vec<Vec<f32>> = (0..ch).map(|_| Vec::with_capacity(cap)).collect();
    let mut tmp: Vec<Vec<f32>> = vec![vec![0.0; BLOCK]; ch];
    let zeros = vec![vec![0.0f32; BLOCK]; ch];
    let mut block_ns = Vec::with_capacity(cap / BLOCK + 16);

    let mut pad = latency.start_pad;
    while pad > 0 {
        let n = pad.min(BLOCK);
        let (s, c) = slices(&zeros, 0, n);
        rb.process(&s[..c], false);
        pad -= n;
    }

    let warm_frames = sr as usize;
    let mut produced = 0usize;
    let mut to_drop = latency.start_delay;
    let mut pos = 0usize;
    let mut sent_last = false;
    let (mut allocs_param, mut param_changes, mut stalls) = (0, 0, 0);
    let a_start = alloc_count::ALLOCS.load(Ordering::SeqCst);
    let mut a_after_warm = None;
    alloc_count::ENABLED.store(true, Ordering::SeqCst);
    let cpu0 = thread_cpu();
    loop {
        let t0 = Instant::now();
        while !sent_last {
            match rb.available() {
                None => break,
                Some(a) if a >= BLOCK => break,
                _ => {}
            }
            let (s, p) = params(pos);
            if s != speed || p != pitch {
                let a0 = alloc_count::ALLOCS.load(Ordering::Relaxed);
                if s != speed {
                    rb.set_speed(s);
                }
                if p != pitch {
                    rb.set_pitch_scale(p);
                }
                allocs_param += alloc_count::ALLOCS.load(Ordering::Relaxed) - a0;
                param_changes += 1;
                (speed, pitch) = (s, p);
            }
            let need = rb.samples_required();
            let n = if need == 0 { BLOCK } else { need.min(BLOCK) }.min(len - pos);
            sent_last = pos + n >= len;
            let (sl, c) = slices(input, pos, n);
            rb.process(&sl[..c], sent_last);
            pos += n;
        }
        let Some(avail) = rb.available() else { break };
        let want = avail.min(BLOCK);
        let got = {
            let mut o: [&mut [f32]; MAX_CHANNELS] = Default::default();
            for (d, t) in o.iter_mut().zip(tmp.iter_mut()) {
                *d = &mut t[..want];
            }
            rb.retrieve(&mut o[..ch])
        };
        let skip = to_drop.min(got);
        to_drop -= skip;
        for (o, t) in out.iter_mut().zip(&tmp) {
            o.extend_from_slice(&t[skip..got]);
        }
        produced += got - skip;
        block_ns.push(t0.elapsed().as_nanos() as u64);
        if a_after_warm.is_none() && produced >= warm_frames {
            a_after_warm = Some(alloc_count::ALLOCS.load(Ordering::SeqCst));
        }
        if got == 0 && sent_last {
            stalls += 1;
            if stalls > 100 {
                break;
            }
        }
    }
    let cpu_s = thread_cpu() - cpu0;
    alloc_count::ENABLED.store(false, Ordering::SeqCst);
    let a_end = alloc_count::ALLOCS.load(Ordering::SeqCst);
    let a_warm = a_after_warm.unwrap_or(a_end);
    Run {
        out,
        cpu_s,
        block_ns,
        latency,
        allocs_warmup: a_warm - a_start,
        allocs_steady: (a_end - a_warm).saturating_sub(allocs_param),
        allocs_param,
        param_changes,
    }
}

/// Offline (studied) mode: study everything, then process; output needs no alignment.
fn run_offline(engine: Engine, sr: u32, input: &[Vec<f32>], speed: f64) -> usize {
    let ch = input.len();
    let len = input[0].len();
    let mut rb = RubberBand::new(StretchConfig {
        sample_rate: sr,
        channels: ch,
        max_block: BLOCK,
        engine,
        realtime: false,
    });
    rb.set_speed(speed);
    rb.set_expected_input_duration(len);
    let mut pos = 0;
    while pos < len {
        let n = BLOCK.min(len - pos);
        let (s, c) = slices(input, pos, n);
        rb.study(&s[..c], pos + n >= len);
        pos += n;
    }
    let mut tmp: Vec<Vec<f32>> = vec![vec![0.0; BLOCK]; ch];
    let mut total = 0;
    let mut drain = |rb: &mut RubberBand| {
        while let Some(a) = rb.available() {
            if a == 0 {
                break;
            }
            let mut o: [&mut [f32]; MAX_CHANNELS] = Default::default();
            for (d, t) in o.iter_mut().zip(tmp.iter_mut()) {
                *d = &mut t[..a.min(BLOCK)];
            }
            total += rb.retrieve(&mut o[..ch]);
        }
    };
    pos = 0;
    while pos < len {
        let n = BLOCK.min(len - pos);
        let (s, c) = slices(input, pos, n);
        rb.process(&s[..c], pos + n >= len);
        pos += n;
        drain(&mut rb);
    }
    drain(&mut rb);
    total
}

// ---------------------------------------------------------------- analysis

/// Peak frequency of the centre `n_fft` frames (Hann window, log-parabolic interpolation).
fn peak_freq(x: &[f32], sr: u32, n_fft: usize, centre: usize) -> f64 {
    let start = centre
        .saturating_sub(n_fft / 2)
        .min(x.len().saturating_sub(n_fft));
    let mut buf: Vec<Complex<f64>> = (0..n_fft)
        .map(|i| {
            let w = 0.5 - 0.5 * (2.0 * PI * i as f64 / n_fft as f64).cos();
            Complex::new(x[start + i] as f64 * w, 0.0)
        })
        .collect();
    FftPlanner::new().plan_fft_forward(n_fft).process(&mut buf);
    let mag: Vec<f64> = buf[..n_fft / 2]
        .iter()
        .map(|c| c.norm().max(1e-30).ln())
        .collect();
    let lo = (30.0 * n_fft as f64 / sr as f64) as usize;
    let k = (lo..mag.len() - 1)
        .max_by(|&a, &b| mag[a].total_cmp(&mag[b]))
        .unwrap_or(lo);
    let (a, b, c) = (mag[k - 1], mag[k], mag[k + 1]);
    let d = 0.5 * (a - c) / (a - 2.0 * b + c);
    (k as f64 + d) * sr as f64 / n_fft as f64
}

/// Mean frequency from positive-going zero crossings (linear interpolation) of the middle 80%.
fn zc_freq(x: &[f32], sr: u32) -> f64 {
    let x = &x[x.len() / 10..x.len() * 9 / 10];
    let mut first = None;
    let mut last = 0.0;
    let mut n = 0usize;
    for i in 1..x.len() {
        if x[i - 1] < 0.0 && x[i] >= 0.0 {
            let t = (i - 1) as f64 + (-x[i - 1] / (x[i] - x[i - 1])) as f64;
            if first.is_none() {
                first = Some(t);
            } else {
                n += 1;
            }
            last = t;
        }
    }
    n as f64 * sr as f64 / (last - first.unwrap_or(0.0))
}

/// Click positions: argmax |x| in a window around each expected position.
/// Returns (mean offset, std dev) in frames of (found - expected).
fn click_offsets(x: &[f32], expected: &[f64], radius: usize) -> (f64, f64) {
    let d: Vec<f64> = expected
        .iter()
        .filter(|&&e| (e as usize) + radius < x.len() && e as usize >= radius)
        .map(|&e| {
            let lo = e as usize - radius;
            (lo + argmax_abs(&x[lo..lo + 2 * radius])) as f64 - e
        })
        .collect();
    let m = d.iter().sum::<f64>() / d.len() as f64;
    let v = d.iter().map(|v| (v - m).powi(2)).sum::<f64>() / d.len() as f64;
    (m, v.sqrt())
}

fn cents(f: f64, reference: f64) -> f64 {
    1200.0 * (f / reference).log2()
}

fn argmax_abs(x: &[f32]) -> usize {
    (0..x.len())
        .max_by(|&a, &b| x[a].abs().total_cmp(&x[b].abs()))
        .unwrap_or(0)
}

/// Glitch metrics for a 0.5-amplitude sine. Returns (min rms ratio, max rms ratio,
/// max |2nd difference| relative to an ideal sine's, short-window pitch min/max cents).
fn glitch_metrics(x: &[f32], sr: u32, f_expected: f64) -> (f64, f64, f64, f64, f64) {
    let trim = (0.3 * sr as f64) as usize;
    let x = &x[trim..x.len() - trim];
    let win = sr as usize / 100;
    let ideal_rms = 0.5 / 2f64.sqrt();
    let (mut rmin, mut rmax) = (f64::MAX, 0.0f64);
    for w in x.chunks_exact(win) {
        let r = (w.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / win as f64).sqrt();
        rmin = rmin.min(r / ideal_rms);
        rmax = rmax.max(r / ideal_rms);
    }
    let ideal_d2 = 0.5 * (2.0 * PI * f_expected / sr as f64).powi(2);
    let d2 = x
        .windows(3)
        .map(|w| (w[2] - 2.0 * w[1] + w[0]).abs() as f64)
        .fold(0.0, f64::max);
    let (mut pmin, mut pmax) = (f64::MAX, f64::MIN);
    let n = 8192;
    let mut c = n / 2;
    while c + n / 2 < x.len() {
        let p = cents(peak_freq(x, sr, n, c), f_expected);
        pmin = pmin.min(p);
        pmax = pmax.max(p);
        c += n / 2;
    }
    (rmin, rmax, d2 / ideal_d2, pmin, pmax)
}

fn pct(s: f64) -> String {
    format!("{:.0}%", s * 100.0)
}

fn percentile(v: &[u64], p: f64) -> f64 {
    let mut s = v.to_vec();
    s.sort_unstable();
    s[((s.len() - 1) as f64 * p) as usize] as f64 / 1e6
}

// ---------------------------------------------------------------- sections

fn section_cpu() {
    println!(
        "\n## (a) CPU: thread CPU time per second of output, 10 s stereo mix, 512-frame blocks\n"
    );
    println!(
        "| engine | rate | speed | CPU s / out s | x real time | block p99 ms | block max ms | block budget ms |"
    );
    println!("|---|---|---|---|---|---|---|---|");
    for e in ENGINES {
        for sr in [44100, 48000] {
            let input = stereo(mix(sr, 10.0));
            for s in SPEEDS {
                let best = (0..3)
                    .map(|_| run_rt(e, sr, &input, &|_| (s, 1.0), 1.0 / s))
                    .min_by(|a, b| a.cpu_s.total_cmp(&b.cpu_s))
                    .expect("runs");
                let out_s = best.out[0].len() as f64 / sr as f64;
                let load = best.cpu_s / out_s;
                println!(
                    "| {} | {} | {} | {:.4} | {:.0}x | {:.2} | {:.2} | {:.2} |",
                    e.label(),
                    sr,
                    pct(s),
                    load,
                    1.0 / load,
                    percentile(&best.block_ns, 0.99),
                    percentile(&best.block_ns, 1.0),
                    BLOCK as f64 * 1000.0 / sr as f64
                );
            }
        }
    }
}

fn section_latency() {
    println!("\n## (b) Latency, (c) pitch, (d) duration\n");
    println!(
        "Latency: start pad (input frames) / start delay (output frames) as reported by the C API, then fed/dropped."
    );
    println!(
        "Click offset: click train (every 0.25 s from 0.5 s, 6 s), each click located by argmax in +-50 ms around"
    );
    println!(
        "input_pos x ratio in the aligned output; mean and std dev of (found - expected). 0 = alignment recipe is exact."
    );
    println!(
        "Pitch: 440 Hz sine, 10 s, 48 kHz. FFT = 65536-pt FFT at the middle; ZC = mean freq from zero crossings of the"
    );
    println!("middle 80%; spread = min..max over 8192-pt windows.");
    println!(
        "Duration: 10 s mix at 44.1 kHz; frames vs round(len/speed). RT = pad + drop + final; offline = studied mode.\n"
    );
    println!(
        "| engine | speed | pad | delay | delay ms @48k | click offset mean / sd (frames) | 440 Hz FFT (cents) | ZC (cents) | 8192-win spread (cents) | RT dur err (frames) | offline dur err (frames) |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|---|");
    for e in ENGINES {
        for s in SPEEDS {
            let sr = 48000;
            let fs = sr as f64;
            let ct = clicks(sr, 6.0, 0.25, 0.9);
            let in_pos: Vec<f64> = (0..ct.len())
                .filter(|&i| ct[i] != 0.0)
                .map(|i| i as f64)
                .collect();
            let r = run_rt(e, sr, &stereo(ct), &|_| (s, 1.0), 1.0 / s);
            let exp: Vec<f64> = in_pos.iter().map(|p| p / s).collect();
            let (cm, csd) = click_offsets(&r.out[0], &exp, (0.05 * fs) as usize);

            let sn = run_rt(
                e,
                sr,
                &stereo(sine(sr, 10.0, 440.0, 0.5)),
                &|_| (s, 1.0),
                1.0 / s,
            );
            let f = peak_freq(&sn.out[0], sr, 65536, sn.out[0].len() / 2);
            let zc = zc_freq(&sn.out[0], sr);
            let (_, _, _, pmin, pmax) = glitch_metrics(&sn.out[0], sr, 440.0);

            let sr2 = 44100;
            let m = stereo(mix(sr2, 10.0));
            let len = m[0].len();
            let exp_len = (len as f64 / s).round() as i64;
            let rt = run_rt(e, sr2, &m, &|_| (s, 1.0), 1.0 / s);
            let off = run_offline(e, sr2, &m, s);
            println!(
                "| {} | {} | {} | {} | {:.1} | {:+.1} / {:.1} | {:+.3} | {:+.3} | {:+.1}..{:+.1} | {:+} | {:+} |",
                e.label(),
                pct(s),
                r.latency.start_pad,
                r.latency.start_delay,
                r.latency.start_delay as f64 * 1000.0 / fs,
                cm,
                csd,
                cents(f, 440.0),
                cents(zc, 440.0),
                pmin,
                pmax,
                rt.out[0].len() as i64 - exp_len,
                off as i64 - exp_len,
            );
        }
    }
    println!("\nPitch shift while stretched (48 kHz, 440 Hz in):\n");
    println!("| engine | speed | shift | expected Hz | measured err (cents) |");
    println!("|---|---|---|---|---|");
    for e in ENGINES {
        for (s, st) in [(0.75, 3.0), (0.5, -5.0), (1.0, 12.0), (0.25, 1.0)] {
            let sr = 48000;
            let scale = 2f64.powf(st / 12.0);
            let r = run_rt(
                e,
                sr,
                &stereo(sine(sr, 10.0, 440.0, 0.5)),
                &|_| (s, scale),
                1.0 / s,
            );
            let f = peak_freq(&r.out[0], sr, 65536, r.out[0].len() / 2);
            println!(
                "| {} | {} | {:+} st | {:.2} | {:+.3} |",
                e.label(),
                pct(s),
                st,
                440.0 * scale,
                cents(f, 440.0 * scale)
            );
        }
    }
}

fn section_live_changes() {
    println!("\n## (e) Parameter changes mid-stream (48 kHz, 0.5-amplitude 440 Hz sine, 12 s)\n");
    println!("Schedules (polled before every process() call, i.e. every <=512 input frames):");
    println!("- const 50%: baseline, no changes");
    println!(
        "- steps: speed jumps every 1 s of input: 100,50,75,25,150,200,100,50,75,25,150,200 %"
    );
    println!(
        "- ramp: speed sweeps 100%->25% (2..6 s) and back (6..10 s), updated per block (slider drag)"
    );
    println!("- pitch steps: speed 75%, pitch jumps every 1 s: 0,+2,-3,+7,0,-12,... st\n");
    println!(
        "rms min/max = 10 ms windowed RMS / ideal (1.0 = perfect); d2 = max |2nd difference| / ideal sine's (clicks >> 1);"
    );
    println!(
        "pitch = 8192-pt FFT windows, relative to the expected pitch of each window (steps excluded: shown for const/ramp only).\n"
    );
    println!(
        "| engine | schedule | changes | rms min | rms max | d2 ratio | pitch min..max (cents) | out frames vs expected |"
    );
    println!("|---|---|---|---|---|---|---|---|");
    let sr = 48000;
    let fs = sr as f64;
    let input = stereo(sine(sr, 12.0, 440.0, 0.5));
    let steps = [1.0, 0.5, 0.75, 0.25, 1.5, 2.0];
    let pitches = [0.0, 2.0, -3.0, 7.0, 0.0, -12.0];
    type Sched = Box<dyn Fn(usize) -> (f64, f64)>;
    let scheds: Vec<(&str, Sched)> = vec![
        ("const 50%", Box::new(|_| (0.5, 1.0))),
        (
            "steps",
            Box::new(move |p| (steps[(p as f64 / fs) as usize % steps.len()], 1.0)),
        ),
        (
            "ramp",
            Box::new(move |p| {
                let t = p as f64 / fs;
                let s = if t < 2.0 {
                    1.0
                } else if t < 6.0 {
                    1.0 - 0.75 * (t - 2.0) / 4.0
                } else if t < 10.0 {
                    0.25 + 0.75 * (t - 6.0) / 4.0
                } else {
                    1.0
                };
                (s, 1.0)
            }),
        ),
        (
            "pitch steps",
            Box::new(move |p| {
                let st = pitches[(p as f64 / fs) as usize % pitches.len()];
                (0.75, 2f64.powf(st / 12.0))
            }),
        ),
    ];
    for e in ENGINES {
        for (name, f) in &scheds {
            let r = run_rt(e, sr, &input, f.as_ref(), 4.0);
            // expected output length = sum over input frames of 1/speed
            let expected: f64 = (0..input[0].len()).step_by(64).map(|p| 64.0 / f(p).0).sum();
            let (rmin, rmax, d2, pmin, pmax) = glitch_metrics(&r.out[0], sr, 440.0);
            let pitch = if name.contains("steps") {
                "n/a".to_string()
            } else {
                format!("{pmin:+.1}..{pmax:+.1}")
            };
            println!(
                "| {} | {} | {} | {:.3} | {:.3} | {:.2} | {} | {:+.0} |",
                e.label(),
                name,
                r.param_changes,
                rmin,
                rmax,
                d2,
                pitch,
                r.out[0].len() as f64 - expected
            );
        }
    }
}

fn section_allocs() {
    println!("\n## Allocation check (malloc/calloc/realloc/memalign interposed in this binary)\n");
    // Sanity check that interposition works at all.
    let (rb, a_new, _) = alloc_count::count(|| {
        RubberBand::new(StretchConfig {
            sample_rate: 48000,
            channels: 2,
            max_block: BLOCK,
            engine: Engine::Finer,
            realtime: true,
        })
    });
    drop(rb);
    println!("sanity: rubberband_new (R3) made {a_new} allocations (must be > 0)\n");
    println!(
        "| engine | schedule | allocs in first 1 s of output | allocs after 1 s (process/retrieve) | allocs in set_*() | set_*() calls |"
    );
    println!("|---|---|---|---|---|---|");
    let sr = 48000;
    let input = stereo(mix(sr, 10.0));
    let fs = sr as f64;
    for e in ENGINES {
        let runs: [(&str, Box<dyn Fn(usize) -> (f64, f64)>); 3] = [
            ("const 75%", Box::new(|_| (0.75, 1.0))),
            (
                "speed steps",
                Box::new(move |p| ([1.0, 0.5, 0.25, 1.5][(p as f64 / fs) as usize % 4], 1.0)),
            ),
            (
                "pitch steps",
                Box::new(move |p| (0.75, [1.0, 1.12, 0.89, 1.5][(p as f64 / fs) as usize % 4])),
            ),
        ];
        for (name, f) in runs {
            let r = run_rt(e, sr, &input, f.as_ref(), 4.0);
            println!(
                "| {} | {} | {} | {} | {} | {} |",
                e.label(),
                name,
                r.allocs_warmup,
                r.allocs_steady,
                r.allocs_param,
                r.param_changes
            );
        }
        let mut rb = RubberBand::new(StretchConfig {
            sample_rate: sr,
            channels: 2,
            max_block: BLOCK,
            engine: e,
            realtime: true,
        });
        let ((), a_reset, _) = alloc_count::count(|| rb.reset());
        println!("| {} | reset() | {} | | | |", e.label(), a_reset);
    }

    // Where do the warm-up allocations happen? Per-call counts for a fresh instance:
    // pad, then process() calls of 512 frames, retrieving everything after each call.
    println!(
        "\nPer-call allocations on a fresh real-time instance (75% speed, 48 kHz, 512-frame calls):\n"
    );
    println!(
        "| engine | prime with start pad | call 1 | call 2 | calls 3-10 | calls 11-400 | after reset(): pad + 400 calls |"
    );
    println!("|---|---|---|---|---|---|---|");
    for e in ENGINES {
        let mut rb = RubberBand::new(StretchConfig {
            sample_rate: sr,
            channels: 2,
            max_block: BLOCK,
            engine: e,
            realtime: true,
        });
        rb.set_speed(0.75);
        let mut tmp = vec![vec![0.0f32; 4096]; 2];
        let mut step = |rb: &mut RubberBand, from: usize, n: usize| {
            alloc_count::count(|| {
                let (s, c) = slices(&input, from, n);
                rb.process(&s[..c], false);
                while let Some(a) = rb.available() {
                    if a == 0 {
                        break;
                    }
                    let (l, r) = tmp.split_at_mut(1);
                    let n = a.min(4096);
                    rb.retrieve(&mut [&mut l[0][..n], &mut r[0][..n]]);
                }
            })
            .1
        };
        let pad = rb.latency().start_pad;
        let mut a_pad = 0;
        let mut p = 0;
        while p < pad {
            let n = BLOCK.min(pad - p);
            a_pad += step(&mut rb, 0, n);
            p += n;
        }
        let c: Vec<usize> = (0..400)
            .map(|i| step(&mut rb, (i * BLOCK) % 200_000, BLOCK))
            .collect();
        rb.reset();
        let mut after = 0;
        p = 0;
        while p < pad {
            let n = BLOCK.min(pad - p);
            after += step(&mut rb, 0, n);
            p += n;
        }
        after += (0..400)
            .map(|i| step(&mut rb, (i * BLOCK) % 200_000, BLOCK))
            .sum::<usize>();
        println!(
            "| {} | {} | {} | {} | {} | {} | {} |",
            e.label(),
            a_pad,
            c[0],
            c[1],
            c[2..10].iter().sum::<usize>(),
            c[10..].iter().sum::<usize>(),
            after
        );
    }
}

/// When do the reported latency values reflect the time ratio?
fn section_probe() {
    println!("\n## Latency probe: start delay as reported at different moments (48 kHz)\n");
    println!(
        "| engine | speed | before any process() | after pad processed | after 1 s of input |"
    );
    println!("|---|---|---|---|---|");
    let sr = 48000;
    let input = stereo(mix(sr, 2.0));
    for e in ENGINES {
        for s in SPEEDS {
            let mut rb = RubberBand::new(StretchConfig {
                sample_rate: sr,
                channels: 2,
                max_block: BLOCK,
                engine: e,
                realtime: true,
            });
            rb.set_speed(s);
            let l0 = rb.latency();
            let zeros = vec![vec![0.0f32; BLOCK]; 2];
            let mut tmp = vec![vec![0.0f32; 1 << 16]; 2];
            let mut p = 0;
            while p < l0.start_pad {
                let n = BLOCK.min(l0.start_pad - p);
                let (sl, c) = slices(&zeros, 0, n);
                rb.process(&sl[..c], false);
                p += n;
            }
            let l1 = rb.latency();
            for i in 0..(sr as usize / BLOCK) {
                let (sl, c) = slices(&input, i * BLOCK, BLOCK);
                rb.process(&sl[..c], false);
                let a = rb.available().unwrap_or(0);
                let (l, r) = tmp.split_at_mut(1);
                rb.retrieve(&mut [&mut l[0][..a], &mut r[0][..a]]);
            }
            let l2 = rb.latency();
            println!(
                "| {} | {} | pad {} / delay {} | pad {} / delay {} | pad {} / delay {} |",
                e.label(),
                pct(s),
                l0.start_pad,
                l0.start_delay,
                l1.start_pad,
                l1.start_delay,
                l2.start_pad,
                l2.start_delay
            );
        }
    }
}

fn main() {
    let which = std::env::args().nth(1).unwrap_or_else(|| "all".into());
    let rb = RubberBand::new(StretchConfig {
        sample_rate: 48000,
        channels: 2,
        max_block: BLOCK,
        engine: Engine::Finer,
        realtime: true,
    });
    println!("# Rubber Band spike results\n");
    println!(
        "Rubber Band 4.0.0, engine version (R3 instance): {}. Options: RealTime | ThreadingNever | ChannelsTogether | PitchHighConsistency (+ TransientsMixed for \"R2 mixed\", + WindowShort for \"R3 short\"). Machine: i7-8650U, 8 threads.",
        rb.engine_version()
    );
    drop(rb);
    let all = which == "all";
    if all || which == "alloc" {
        section_allocs();
    }
    if all || which == "probe" {
        section_probe();
    }
    if all || which == "latency" {
        section_latency();
    }
    if all || which == "live" {
        section_live_changes();
    }
    if all || which == "cpu" {
        section_cpu();
    }
}
