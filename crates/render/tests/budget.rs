// SPDX-License-Identifier: GPL-3.0-or-later
//! Performance budgets (t5-a1 section 4). Timing is flaky in debug builds and on loaded
//! machines, so these are `#[ignore]`d and never run by `cargo test`. Run them with
//! `cargo xtask bench-check` (release build). Each figure is the best of three runs.
#![allow(clippy::unwrap_used)]

mod common;

use std::sync::atomic::AtomicBool;
use std::time::Instant;

use common::{CLIP_SECS, clip, live_chain, pcm_of, run_live};
use slowdown_render::{Settings, render};
use slowdown_types::{Quality, Speed};

/// Live, 50 % speed, +2 st, stereo 48 kHz: at most this fraction of one core, per mode.
const LIVE_MAX_CPU: f64 = 0.25;
/// Offline render: at least this many times real time.
const RENDER_MIN_X: f64 = 5.0;

fn live_cpu(q: Quality) -> f64 {
    let mut chain = live_chain(q);
    run_live(&mut chain, 1.0);
    let secs = 8.0;
    (0..3)
        .map(|_| {
            let t = Instant::now();
            std::hint::black_box(run_live(&mut chain, secs));
            t.elapsed().as_secs_f64() / secs
        })
        .fold(f64::MAX, f64::min)
}

fn render_x(q: Quality) -> f64 {
    let pcm = pcm_of(&clip(), "budget");
    let s = Settings {
        speed: Speed::from_percent(70.0).value,
        quality: q,
        ..Settings::default()
    };
    let out_secs = CLIP_SECS / 0.7;
    let best = (0..3)
        .map(|_| {
            let t = Instant::now();
            render(&pcm, &s, &AtomicBool::new(false), &mut |_| {}).unwrap();
            t.elapsed().as_secs_f64()
        })
        .fold(f64::MAX, f64::min);
    out_secs / best
}

#[test]
#[ignore = "timing; run via `cargo xtask bench-check` in release"]
fn live_cpu_budget() {
    for q in Quality::ALL {
        let cpu = live_cpu(q);
        eprintln!(
            "live {}: {:.1} % of one core (budget {:.0} %)",
            q.name(),
            cpu * 100.0,
            LIVE_MAX_CPU * 100.0
        );
        assert!(
            cpu <= LIVE_MAX_CPU,
            "live {} uses {:.1} % of a core",
            q.name(),
            cpu * 100.0
        );
    }
}

#[test]
#[ignore = "timing; run via `cargo xtask bench-check` in release"]
fn render_speed_budget() {
    for q in Quality::ALL {
        let x = render_x(q);
        eprintln!(
            "render {}: {:.1}x real time (budget {RENDER_MIN_X}x)",
            q.name(),
            x
        );
        assert!(
            x >= RENDER_MIN_X,
            "render {} only {x:.1}x real time",
            q.name()
        );
    }
}
