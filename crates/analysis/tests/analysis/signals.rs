// SPDX-License-Identifier: GPL-3.0-or-later
//! Generated test signals (clicks, swing, chords) and the beat F-measure.

use lento_analysis::{Analysis, Config};

/// Seeded xorshift, so signals are deterministic.
pub struct Rng(pub u64);

impl Rng {
    pub fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 23) as f32 - 1.0
    }
}

/// Adds one click at `t` seconds to interleaved `out`: a 30 ms decaying 1.5 kHz tone plus
/// a noise burst; `accent` adds a 70 Hz thump and doubles the level.
pub fn add_click(out: &mut [f32], channels: usize, rate: u32, t: f64, gain: f32, accent: bool) {
    let frames = out.len() / channels;
    let start = (t * rate as f64).round() as usize;
    let len = (0.03 * rate as f64) as usize;
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15 ^ start as u64);
    let g = if accent { gain * 2.0 } else { gain };
    for i in 0..len {
        let f = start + i;
        if f >= frames {
            break;
        }
        let s = i as f32 / rate as f32;
        let env = (-s / 0.006).exp();
        let mut v = env * (0.6 * (std::f32::consts::TAU * 1500.0 * s).sin() + 0.4 * rng.unit());
        if accent {
            v += (-s / 0.02).exp() * (std::f32::consts::TAU * 70.0 * s).sin();
        }
        for c in 0..channels {
            out[f * channels + c] += g * v;
        }
    }
}

/// Click times of a constant tempo starting at `first`.
pub fn beat_times(bpm: f64, first: f64, dur: f64) -> Vec<f64> {
    let p = 60.0 / bpm;
    (0..)
        .map(|k| first + k as f64 * p)
        .take_while(|&t| t < dur - 0.05)
        .collect()
}

/// Click track: `dur` seconds, first click at 0.37 s, every `accent_every`-th click accented.
pub fn click_track(
    bpm: f64,
    dur: f64,
    rate: u32,
    channels: usize,
    accent_every: Option<usize>,
) -> Vec<f32> {
    let mut out = vec![0.0; (dur * rate as f64) as usize * channels];
    for (k, t) in beat_times(bpm, 0.37, dur).into_iter().enumerate() {
        let accent = accent_every.is_some_and(|m| k % m == 0);
        add_click(&mut out, channels, rate, t, 0.25, accent);
    }
    out
}

/// Swing: loud click on each beat, softer click on the off-beat delayed to 2/3 of the beat.
pub fn swing_track(bpm: f64, dur: f64, rate: u32) -> Vec<f32> {
    let mut out = vec![0.0; (dur * rate as f64) as usize];
    let p = 60.0 / bpm;
    for t in beat_times(bpm, 0.37, dur) {
        add_click(&mut out, 1, rate, t, 0.3, false);
        if t + p * 2.0 / 3.0 < dur - 0.05 {
            add_click(&mut out, 1, rate, t + p * 2.0 / 3.0, 0.15, false);
        }
    }
    out
}

/// Chord sequence (MIDI notes per chord), `chord_s` seconds each, harmonic tones (6 partials,
/// 1/h), 10 ms fades; `cents` detunes everything.
pub fn chords(seq: &[&[u8]], chord_s: f64, rate: u32, cents: f64) -> Vec<f32> {
    let n = (chord_s * rate as f64) as usize;
    let fade = (0.01 * rate as f64) as usize;
    let mut out = vec![0.0f32; n * seq.len()];
    for (c, notes) in seq.iter().enumerate() {
        for &m in *notes {
            let f0 = 440.0 * 2f64.powf((m as f64 - 69.0 + cents / 100.0) / 12.0);
            for h in 1..=6 {
                let f = f0 * h as f64;
                if f > rate as f64 * 0.45 {
                    break;
                }
                let a = 0.08 / h as f64;
                for i in 0..n {
                    let env = (i.min(n - 1 - i) as f64 / fade as f64).min(1.0);
                    let ph = std::f64::consts::TAU * f * i as f64 / rate as f64;
                    out[c * n + i] += (a * env * ph.sin()) as f32;
                }
            }
        }
    }
    out
}

/// Beat F-measure: each estimate matches at most one truth beat within `tol` seconds.
pub fn f_measure(est: &[f64], truth: &[f64], tol: f64) -> f64 {
    if est.is_empty() || truth.is_empty() {
        return 0.0;
    }
    let mut used = vec![false; truth.len()];
    let mut hits = 0usize;
    for &e in est {
        if let Some(j) = (0..truth.len()).find(|&j| !used[j] && (truth[j] - e).abs() <= tol) {
            used[j] = true;
            hits += 1;
        }
    }
    let p = hits as f64 / est.len() as f64;
    let r = hits as f64 / truth.len() as f64;
    if hits == 0 {
        0.0
    } else {
        2.0 * p * r / (p + r)
    }
}

/// `analyze` with the default config and no cancel.
pub fn run(samples: &[f32], channels: usize, rate: u32) -> Analysis {
    lento_analysis::analyze(samples, channels, rate, &Config::default(), &mut |_| true)
        .expect("not cancelled")
}
