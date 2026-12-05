// SPDX-License-Identifier: GPL-3.0-or-later
//! AC1: a list of named stems, any count, sample-aligned, summing to the input.

use std::sync::atomic::AtomicBool;

use lento_stems::{FakeSeparator, StemSeparator};

fn check(n: usize) {
    let dir = tempfile::tempdir().unwrap();
    let pcm = super::song(dir.path(), 1.0);
    let mut sep: Box<dyn StemSeparator> = Box::new(FakeSeparator::new(n));
    assert_eq!(sep.stem_names().len(), n);
    assert_eq!(sep.stem_set().names, sep.stem_names());
    let stems = sep
        .separate(&pcm, &|_| {}, &AtomicBool::new(false))
        .unwrap();
    assert_eq!(stems.len(), n);
    assert_eq!(stems.names(), sep.stem_names());
    let input = pcm.to_interleaved();
    let mut sum = vec![0.0f32; input.len()];
    for s in &stems {
        assert_eq!(s.pcm.sample_rate, pcm.sample_rate());
        assert_eq!(s.pcm.channels, pcm.channels());
        assert_eq!(s.pcm.samples.len(), input.len());
        for (a, b) in sum.iter_mut().zip(&s.pcm.samples) {
            *a += b;
        }
    }
    assert_eq!(sum, input);
}

#[test]
fn three_stems_sum_exactly_to_input() {
    check(3);
}

#[test]
fn five_stems_sum_exactly_to_input() {
    check(5);
}
