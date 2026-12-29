// SPDX-License-Identifier: GPL-3.0-or-later
//! M7 exit measurements on generated signals. Run with
//! cargo test -p lento-analysis --test analysis accuracy:: -- --ignored --nocapture

use crate::key::{A_MINOR, C_MAJOR};
use crate::signals::{add_click, beat_times, chords, f_measure, run};
use lento_analysis::Mode;

const RATE: u32 = 44_100;

#[test]
#[ignore = "manual M7 accuracy report"]
fn rhythm() {
    let mut strict = 0;
    let mut relaxed = 0;
    let mut beat_f = 0.0;
    let mut bar_f = 0.0;
    let mut count = 0;
    for bpm in [70.0, 100.0, 128.0, 174.0] {
        for meter in [3, 4] {
            for phase in [0, 1] {
                let truth = beat_times(bpm, 0.37, 30.0);
                let mut pcm = vec![0.0; 30 * RATE as usize];
                for (i, &t) in truth.iter().enumerate() {
                    add_click(&mut pcm, 1, RATE, t, 0.25, i % meter == phase);
                }
                let a = run(&pcm, 1, RATE);
                let ratio = a.tempo.map_or(0.0, |t| t.bpm / bpm);
                let close = |factor: f64| (ratio / factor - 1.0).abs() <= 0.04;
                strict += i32::from(close(1.0));
                relaxed += i32::from([1.0, 0.5, 2.0, 1.0 / 3.0, 3.0].into_iter().any(close));

                // Determine the bar phase before trimming the first five seconds.
                let first = a.downbeat_s.map_or(a.beats.len(), |d| {
                    a.beats
                        .iter()
                        .position(|&b| b == d)
                        .expect("downbeat is a beat")
                });
                let events = |times: &[f64], start, step| {
                    times
                        .iter()
                        .copied()
                        .skip(start)
                        .step_by(step)
                        .filter(|&t| t >= 5.0)
                        .collect::<Vec<_>>()
                };
                let beat = f_measure(&events(&a.beats, 0, 1), &events(&truth, 0, 1), 0.070);
                let bars = f_measure(
                    &events(&a.beats, first, usize::from(a.beats_per_bar)),
                    &events(&truth, phase, meter),
                    0.070,
                );
                eprintln!(
                    "{bpm} BPM {meter}/4 phase {phase}: ratio {ratio:.3}, beat F {beat:.3}, downbeat F {bars:.3}"
                );
                beat_f += beat;
                bar_f += bars;
                count += 1;
            }
        }
    }
    let n = f64::from(count);
    eprintln!(
        "Accuracy1 {strict}/{count}, Accuracy2 {relaxed}/{count}, mean beat F {:.4}, mean downbeat F {:.4}",
        beat_f / n,
        bar_f / n
    );
    assert_eq!(strict, count);
    assert!(beat_f / n >= 0.95 && bar_f / n >= 0.95);
}

#[test]
#[ignore = "manual M7 accuracy report"]
fn keys() {
    for cents in [0.0, -30.0, 30.0] {
        assert_eq!(measure_keys(cents), 24);
    }
}

fn measure_keys(cents: f64) -> usize {
    let mut exact = 0;
    let mut score = 0.0;
    for (base, mode, cadence) in [(0, Mode::Major, C_MAJOR), (9, Mode::Minor, A_MINOR)] {
        for shift in 0..12 {
            let tonic = (base + shift) % 12;
            let notes = cadence.map(|chord| chord.iter().map(|n| n + shift).collect::<Vec<_>>());
            let seq: Vec<_> = notes.iter().map(Vec::as_slice).cycle().take(16).collect();
            let a = run(&chords(&seq, 1.0, RATE, cents), 1, RATE);
            let Some(k) = a.key else {
                eprintln!("{tonic} {mode:?}: no key");
                continue;
            };
            let delta = (k.tonic + 12 - tonic) % 12;
            score += match (k.mode == mode, delta) {
                (true, 0) => {
                    exact += 1;
                    1.0
                }
                (true, 7) => 0.5,
                (false, 0) => 0.2,
                (false, 9) if mode == Mode::Major => 0.3,
                (false, 3) if mode == Mode::Minor => 0.3,
                _ => 0.0,
            };
            if (k.tonic, k.mode) != (tonic, mode) {
                eprintln!("{tonic} {mode:?}: got {}", k.name());
            }
        }
    }
    eprintln!(
        "{cents} cents: key exact {exact}/24, weighted {:.4}",
        score / 24.0
    );
    exact
}
