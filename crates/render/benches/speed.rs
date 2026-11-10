// SPDX-License-Identifier: GPL-3.0-or-later
//! criterion benchmarks (M1-12): one live callback of the chain, and a whole offline
//! render. Budgets (t5-a1): live R3 finer <= 25 % of one core, render >= 5x real time.
//! Run `cargo bench -p slowdown-render`; the pass/fail check is `cargo xtask bench-check`.
#![allow(clippy::unwrap_used)]

#[path = "../tests/common/mod.rs"]
mod common;

use std::sync::atomic::AtomicBool;

use common::{BLOCK, clip, live_chain, pcm_of, run_live};
use criterion::{Criterion, criterion_group, criterion_main};
use slowdown_render::{Settings, render};
use slowdown_types::{Quality, Speed};

fn live(c: &mut Criterion) {
    let mut g = c.benchmark_group("live_chain_512_frames");
    for q in Quality::ALL {
        let mut chain = live_chain(q);
        run_live(&mut chain, 1.0); // settle
        let mut buf = vec![0.0f32; 2 * BLOCK];
        g.bench_function(q.name(), |b| b.iter(|| chain.process(&mut buf)));
    }
    g.finish();
}

fn offline(c: &mut Criterion) {
    let pcm = pcm_of(&clip(), "bench");
    let mut g = c.benchmark_group("render_6s_at_70pct");
    g.sample_size(10);
    for q in Quality::ALL {
        let s = Settings {
            speed: Speed::from_percent(70.0).value,
            quality: q,
            ..Settings::default()
        };
        g.bench_function(q.name(), |b| {
            b.iter(|| render(&pcm, &s, &AtomicBool::new(false), &mut |_| {}).unwrap())
        });
    }
    g.finish();
}

criterion_group!(benches, live, offline);
criterion_main!(benches);
