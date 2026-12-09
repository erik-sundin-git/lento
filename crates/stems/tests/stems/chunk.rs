// SPDX-License-Identifier: GPL-3.0-or-later
//! M5-11 AC2/AC3: chunking and overlap-add with fake "models" (no onnxruntime, no model file).

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};

use lento_stems::StemError;
use lento_stems::chunk::{
    HTDEMUCS_SEGMENT, Segment, segment_starts, separate_chunked, triangular_weights,
};

/// Interleaved test signal with a DC offset (exercises the mean handling).
fn signal(frames: usize, channels: usize) -> Vec<f32> {
    (0..frames * channels)
        .map(|i| {
            0.1 + 0.5 * (i as f32 * 0.013).sin() + 0.2 * ((i * 7919 % 101) as f32 / 101.0 - 0.5)
        })
        .collect()
}

/// "Model" that splits its input over `sources` with fixed gains summing to 1.
fn split_model(
    sources: usize,
    channels: usize,
    segment: usize,
) -> impl FnMut(Segment, Vec<f32>) -> Result<Vec<f32>, StemError> {
    let total = (sources * (sources + 1) / 2) as f32;
    move |_, x| {
        assert_eq!(x.len(), channels * segment);
        Ok((0..sources)
            .flat_map(|k| x.iter().map(move |v| v * (k + 1) as f32 / total))
            .collect())
    }
}

fn check_sum(frames: usize, channels: usize, sources: usize, segment: usize) {
    let mix = signal(frames, channels);
    let mut model = split_model(sources, channels, segment);
    let out = separate_chunked(
        &mix,
        channels,
        sources,
        segment,
        0.25,
        &|_| {},
        &AtomicBool::new(false),
        &mut model,
    )
    .unwrap();
    assert_eq!(out.len(), sources);
    for s in &out {
        assert_eq!(s.len(), mix.len(), "frames {frames}");
    }
    for (i, x) in mix.iter().enumerate() {
        let sum: f32 = out.iter().map(|s| s[i]).sum();
        assert!(
            (sum - x).abs() < 1e-6,
            "frames {frames} ch {channels} S {sources} at {i}: {sum} vs {x}"
        );
    }
}

#[test]
fn sources_sum_to_input_for_any_length() {
    let seg = 100; // stride 75
    for frames in [1, 2, 37, 99, 100, 101, 175, 200, 250, 300, 1000, 1234] {
        for channels in [1, 2] {
            check_sum(frames, channels, 4, seg);
        }
    }
}

#[test]
fn three_and_five_sources_sum_to_input() {
    for sources in [3, 5] {
        for frames in [1, 50, 100, 400, 977] {
            check_sum(frames, 2, sources, 100);
        }
    }
}

#[test]
fn real_segment_length_one_sample_and_exact_multiple() {
    check_sum(1, 2, 4, HTDEMUCS_SEGMENT);
    check_sum(2 * HTDEMUCS_SEGMENT, 2, 4, HTDEMUCS_SEGMENT);
}

#[test]
fn empty_input_gives_empty_sources() {
    let mut model = split_model(3, 2, 10);
    let out = separate_chunked(
        &[],
        2,
        3,
        10,
        0.25,
        &|_| {},
        &AtomicBool::new(false),
        &mut model,
    )
    .unwrap();
    assert_eq!(out, vec![Vec::<f32>::new(); 3]);
}

#[test]
fn segments_cover_input_with_quarter_overlap() {
    assert_eq!(segment_starts(1, 100, 0.25), vec![0]);
    assert_eq!(segment_starts(100, 100, 0.25), vec![0]);
    assert_eq!(segment_starts(101, 100, 0.25), vec![0, 75]);
    assert_eq!(segment_starts(250, 100, 0.25), vec![0, 75, 150]);
    for n in 1..600 {
        let s = segment_starts(n, 100, 0.25);
        assert!(s.last().unwrap() + 100 >= n);
    }
    let w = triangular_weights(10);
    assert_eq!(w, vec![0.2, 0.4, 0.6, 0.8, 1.0, 1.0, 0.8, 0.6, 0.4, 0.2]);
}

#[test]
fn model_gets_zero_padded_normalised_segments() {
    let (frames, seg) = (130, 100);
    let mix = signal(frames, 2);
    let seen = RefCell::new(Vec::new());
    let mut model = |s: Segment, x: Vec<f32>| {
        assert!(x[s.len..seg].iter().all(|&v| v == 0.0));
        seen.borrow_mut().push(s);
        Ok(vec![0.0; 3 * 2 * seg])
    };
    separate_chunked(
        &mix,
        2,
        3,
        seg,
        0.25,
        &|_| {},
        &AtomicBool::new(false),
        &mut model,
    )
    .unwrap();
    let seen = seen.into_inner();
    assert_eq!(
        seen,
        vec![
            Segment {
                index: 0,
                count: 2,
                start: 0,
                len: 100
            },
            Segment {
                index: 1,
                count: 2,
                start: 75,
                len: 55
            },
        ]
    );
}

#[test]
fn constant_model_output_is_weight_normalised() {
    // Each source outputs 1.0 everywhere: after weight normalisation every frame is std + mean/S.
    let mix: Vec<f32> = (0..500)
        .map(|i| if i % 2 == 0 { 1.0 } else { -1.0 })
        .collect(); // mono, mean 0, std ~1
    let mut model = |_: Segment, _: Vec<f32>| Ok(vec![1.0; 2 * 64]);
    let out = separate_chunked(
        &mix,
        1,
        2,
        64,
        0.25,
        &|_| {},
        &AtomicBool::new(false),
        &mut model,
    )
    .unwrap();
    let std = (500.0f32 / 499.0).sqrt();
    for s in &out {
        assert!(s.iter().all(|v| (v - std).abs() < 1e-5), "{:?}", &s[..4]);
    }
}

#[test]
fn progress_per_segment_reaches_one() {
    let mix = signal(1000, 2);
    let reports = RefCell::new(Vec::new());
    let mut model = split_model(4, 2, 100);
    separate_chunked(
        &mix,
        2,
        4,
        100,
        0.25,
        &|p| reports.borrow_mut().push(p),
        &AtomicBool::new(false),
        &mut model,
    )
    .unwrap();
    let r = reports.into_inner();
    assert_eq!(r.len(), segment_starts(1000, 100, 0.25).len());
    assert!(r.windows(2).all(|w| w[0] < w[1]));
    assert_eq!(*r.last().unwrap(), 1.0);
}

#[test]
fn cancel_stops_before_the_next_segment() {
    let mix = signal(1000, 2);
    let cancel = AtomicBool::new(false);
    let calls = Cell::new(0);
    let mut inner = split_model(4, 2, 100);
    let mut model = |s: Segment, x: Vec<f32>| {
        calls.set(calls.get() + 1);
        if s.index == 1 {
            cancel.store(true, Ordering::Relaxed);
        }
        inner(s, x)
    };
    let r = separate_chunked(&mix, 2, 4, 100, 0.25, &|_| {}, &cancel, &mut model);
    assert!(matches!(r, Err(StemError::Cancelled)));
    assert_eq!(calls.get(), 2);
}

#[test]
fn wrong_model_output_size_is_an_error() {
    let mut model = |_: Segment, _: Vec<f32>| Ok(vec![0.0; 7]);
    let r = separate_chunked(
        &signal(10, 2),
        2,
        4,
        100,
        0.25,
        &|_| {},
        &AtomicBool::new(false),
        &mut model,
    );
    assert!(matches!(r, Err(StemError::Model(_))));
}
