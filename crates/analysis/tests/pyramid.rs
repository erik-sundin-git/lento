// SPDX-License-Identifier: GPL-3.0-or-later
//! `PeakPyramid` against brute force, under a concurrent reader, memory and timing.

use slowdown_analysis::PeakPyramid;
use std::sync::Arc;
use std::time::Instant;

/// Seeded xorshift, so failures reproduce.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    fn sample(&mut self) -> f32 {
        // Mostly in range, sometimes clipping, so clamping is exercised too.
        (self.below(1 << 24) as f32 / (1 << 23) as f32 - 1.0) * 1.1
    }
}

const Q: f32 = 32767.0;
fn q_lo(x: f32) -> f32 {
    (x.clamp(-1.0, 1.0) * Q).floor() as i16 as f32 / Q
}
fn q_hi(x: f32) -> f32 {
    (x.clamp(-1.0, 1.0) * Q).ceil() as i16 as f32 / Q
}

/// Raw min/max over frames `[f0, f1)` of all channels.
fn brute(pcm: &[f32], ch: usize, f0: u64, f1: u64) -> (f32, f32) {
    pcm[f0 as usize * ch..f1 as usize * ch]
        .iter()
        .fold((f32::MAX, f32::MIN), |a, &x| (a.0.min(x), a.1.max(x)))
}

fn fill_in_chunks(py: &PeakPyramid, pcm: &[f32], ch: usize, rng: &mut Rng) {
    let frames = (pcm.len() / ch) as u64;
    let mut f = 0;
    while f < frames {
        let n = (1 + rng.below(5000)).min(frames - f);
        py.fill(f, &pcm[f as usize * ch..(f + n) as usize * ch]);
        f += n;
    }
}

/// Checks every column of one query against the raw samples.
fn check_view(py: &PeakPyramid, pcm: &[f32], ch: usize, a: u64, b: u64, w: usize) {
    let valid = py.valid_frames();
    let mut out = vec![(9.0, 9.0); w + 3];
    let filled = py.columns(a, b, w, &mut out);
    let span = b.saturating_sub(a);
    for (i, &(mn, mx)) in out[..w].iter().enumerate() {
        let c0 = a + (i as u128 * span as u128 / w as u128) as u64;
        let c1 = (a + ((i + 1) as u128 * span as u128 / w as u128) as u64).min(valid);
        if span == 0 || c0 >= valid {
            assert!(
                i >= filled && (mn, mx) == (0.0, 0.0),
                "col {i} of {a}..{b}/{w}"
            );
            continue;
        }
        assert!(i < filled, "col {i} of {a}..{b}/{w}: filled prefix");
        // Exactly the level-0 buckets touched by the column.
        let lo = c0 / 64 * 64;
        let hi = (c1.div_ceil(64) * 64).max(lo + 64).min(valid);
        let (bmn, bmx) = brute(pcm, ch, lo, hi);
        assert_eq!((mn, mx), (q_lo(bmn), q_hi(bmx)), "col {i} of {a}..{b}/{w}");
        if c1 > c0 {
            let (tmn, tmx) = brute(pcm, ch, c0, c1);
            assert!(mn <= tmn.clamp(-1.0, 1.0) + 1e-6 && mx >= tmx.clamp(-1.0, 1.0) - 1e-6);
        }
    }
    assert_eq!(out[w..], [(9.0, 9.0); 3], "wrote past width");
}

#[test]
fn columns_match_brute_force() {
    let mut rng = Rng(0x5EED_1234_ABCD_0001);
    // Lengths cover one level, a ragged top, and three or four levels.
    for &(frames, ch) in &[
        (1u64, 1usize),
        (100, 2),
        (64 * 1024, 1),
        (64 * 1024 + 1, 2),
        (64 * 4096 + 37, 3),
        (64 * 16_384 + 5000, 1),
    ] {
        let pcm: Vec<f32> = (0..frames as usize * ch).map(|_| rng.sample()).collect();
        let py = PeakPyramid::new(ch, frames);
        fill_in_chunks(&py, &pcm, ch, &mut rng);
        assert_eq!(py.valid_frames(), frames);
        check_view(&py, &pcm, ch, 0, frames, 1920);
        check_view(&py, &pcm, ch, 0, frames, 1);
        for _ in 0..60 {
            let a = rng.below(frames + 100);
            let b = a + rng.below(frames + 200 - a);
            let w = 1 + rng.below(700) as usize;
            check_view(&py, &pcm, ch, a, b, w);
        }
        check_view(&py, &pcm, ch, 10, 10, 5);
    }
}

#[test]
fn partial_fill_shows_only_valid_prefix() {
    let mut rng = Rng(7);
    let pcm: Vec<f32> = (0..300_000).map(|_| rng.sample()).collect();
    let py = PeakPyramid::new(1, 300_000);
    assert_eq!(py.fill(0, &pcm[..100_037]), 100_037);
    assert_eq!(py.fill(200_000, &pcm[200_000..]), 0); // a gap: rejected
    assert_eq!(py.valid_frames(), 100_037);
    for w in [1, 77, 1920] {
        check_view(&py, &pcm, 1, 0, 300_000, w);
        check_view(&py, &pcm, 1, 99_000, 101_000, w);
    }
    // Past the capacity is dropped.
    assert_eq!(py.fill(100_037, &pcm[100_037..200_000]), 99_963);
    // Contiguous again: the writer goes on from valid_frames, not stuck behind the gap.
    assert_eq!(py.fill(200_000, &pcm[200_000..]), 100_000);
    assert_eq!(py.fill(300_000, &[1.0; 64]), 0); // past the capacity
    assert_eq!(py.valid_frames(), 300_000);
    check_view(&py, &pcm, 1, 0, 400_000, 1000);
}

#[test]
fn degenerate_inputs() {
    let py = PeakPyramid::new(0, 1000);
    py.fill(0, &[1.0; 10]);
    assert_eq!(py.valid_frames(), 0);
    let empty = PeakPyramid::new(2, 0);
    assert_eq!(empty.levels(), 1);
    let mut out = [(1.0, 1.0); 4];
    assert_eq!(empty.columns(0, 100, 4, &mut out), 0);
    assert_eq!(empty.columns(0, 100, 0, &mut out), 0);
    let nan = PeakPyramid::new(1, 4);
    nan.fill(0, &[f32::NAN, 0.5, f32::NAN, -0.5]);
    assert_eq!(nan.columns(0, 4, 1, &mut out), 1);
    assert_eq!(out[0], (q_lo(-0.5), q_hi(0.5)));
    let inf = PeakPyramid::new(1, 2);
    inf.fill(0, &[f32::INFINITY, f32::NEG_INFINITY]);
    assert_eq!(inf.columns(0, 2, 1, &mut out), 1);
    assert_eq!(out[0], (q_lo(-1.0), q_hi(1.0)));
}

#[test]
fn memory_is_within_1_4x_level_0() {
    for frames in [1u64, 64 * 1025, 48_000 * 600, 44_100 * 3600 + 17] {
        let py = PeakPyramid::new(2, frames);
        let level0 = frames.div_ceil(64) as usize * 4;
        assert!(py.memory_bytes() as f64 <= 1.4 * level0 as f64, "{frames}");
        let top = frames.div_ceil(PeakPyramid::bucket_frames(py.levels() - 1));
        assert!(top <= 1024, "{frames}");
    }
}

#[test]
fn concurrent_reader_never_sees_unfilled_or_torn_pairs() {
    let frames = 48_000 * 5 + 333;
    let mut rng = Rng(42);
    let pcm: Arc<Vec<f32>> = Arc::new((0..frames * 2).map(|_| rng.sample()).collect());
    let py = Arc::new(PeakPyramid::new(2, frames as u64));
    let writer = {
        let (py, pcm) = (py.clone(), pcm.clone());
        std::thread::spawn(move || {
            let mut rng = Rng(99);
            let mut f = 0;
            while f < frames {
                let n = (1 + rng.below(3000) as usize).min(frames - f);
                py.fill(f as u64, &pcm[f * 2..(f + n) * 2]);
                f += n;
                std::thread::yield_now();
            }
        })
    };
    let (w, total) = (97usize, frames as u64);
    let mut out = vec![(0.0, 0.0); w];
    let (mut last, mut reads) = (0, 0);
    while !writer.is_finished() || reads == 0 {
        let valid = py.valid_frames();
        let filled = py.columns(0, total, w, &mut out);
        assert!(filled >= last, "filled went backwards");
        last = filled;
        reads += 1;
        for (i, &(mn, mx)) in out[..filled].iter().enumerate() {
            let c0 = i as u64 * total / w as u64;
            let c1_full = (i + 1) as u64 * total / w as u64;
            let c1 = c1_full.min(valid);
            // A bucket may already hold newer samples, but never less than what is valid,
            // and never anything outside the buckets it covers.
            let (tmn, tmx) = brute(&pcm, 2, c0, c1.max(c0 + 1).min(total));
            let (omn, omx) = brute(
                &pcm,
                2,
                c0 / 64 * 64,
                (c1_full.div_ceil(64) * 64).min(total),
            );
            assert!(mn <= mx, "unfilled pair in col {i}");
            assert!(
                mn <= q_lo(tmn) && mx >= q_hi(tmx),
                "col {i} misses valid data"
            );
            assert!(
                mn >= q_lo(omn) && mx <= q_hi(omx),
                "col {i} has foreign data"
            );
        }
    }
    writer.join().expect("writer");
    assert_eq!(py.columns(0, total, w, &mut out), w);
}

/// p99 in ms of `columns` at 1920 px over a zoom sweep of a 10-minute stereo song (filled
/// with a cheap ramp; only the query is timed). Each sample is the best of 5 back-to-back
/// calls, so preemption on a busy machine doesn't count.
fn columns_p99_ms() -> f64 {
    let frames = 48_000u64 * 600;
    let py = PeakPyramid::new(2, frames);
    let chunk: Vec<f32> = (0..96_000)
        .map(|i| (i % 2000) as f32 / 1000.0 - 1.0)
        .collect();
    for s in (0..frames).step_by(48_000) {
        py.fill(s, &chunk);
    }
    let mut out = vec![(0.0, 0.0); 1920];
    // The views a zoom sweep hits: whole song down to 64 frames per pixel.
    let views: Vec<(u64, u64)> = (0..12)
        .map(|z| (12_345 * z, 12_345 * z + (frames >> z).max(64 * 1920)))
        .collect();
    let mut ms: Vec<f64> = (0..240)
        .map(|k| {
            let (a, b) = views[k % views.len()];
            (0..5)
                .map(|_| {
                    let t = Instant::now();
                    assert_eq!(py.columns(a, b, 1920, &mut out), 1920);
                    t.elapsed().as_secs_f64() * 1e3
                })
                .fold(f64::MAX, f64::min)
        })
        .collect();
    ms.sort_by(f64::total_cmp);
    ms[ms.len() * 99 / 100]
}

/// Always runs, and only catches gross regressions (10x the budget in release), so it
/// holds on a loaded machine and in debug builds.
#[test]
fn columns_at_1920_px_is_not_slow() {
    let bound = if cfg!(debug_assertions) { 20.0 } else { 2.0 };
    let p99 = columns_p99_ms();
    assert!(p99 <= bound, "columns p99 {p99:.3} ms > {bound} ms");
}

/// The ADR 0004 budget: 0.2 ms p99 at 1920 px. Run by `cargo xtask bench-check`.
#[test]
#[ignore = "timing budget; run with cargo xtask bench-check on a quiet machine"]
fn columns_budget_at_1920_px() {
    let p99 = columns_p99_ms();
    println!("analysis columns p99 at 1920 px: {p99:.3} ms (budget 0.2 ms)");
    assert!(p99 <= 0.2, "columns p99 {p99:.3} ms > 0.2 ms");
}
