// SPDX-License-Identifier: GPL-3.0-or-later
//! Helpers shared by the decode integration tests.
#![allow(dead_code)] // each test binary uses a subset

use slowdown_decode::{Pcm, open};
use slowdown_testkit::fixture;

/// Decode fixture `name` fully; `None` when its tools are missing (a message was printed).
pub fn decode(name: &str) -> Option<Pcm> {
    let path = fixture(name)?;
    Some(open(&path).expect(name).decode(|_| {}).expect(name))
}

/// The left channel.
pub fn left(pcm: &Pcm) -> Vec<f32> {
    let ch = pcm.channels() as usize;
    pcm.to_interleaved().chunks(ch).map(|f| f[0]).collect()
}

/// Lag `l` maximising the normalised correlation of `dec[at + l..]` with `reference[at..]`.
/// Positive = `dec` has extra leading frames.
pub fn lag(dec: &[f32], reference: &[f32], at: usize, win: usize, max: i64) -> i64 {
    let r = &reference[at..at + win];
    let mut best = (0, f64::MIN);
    for l in -max..=max {
        let s = (at as i64 + l) as usize;
        let Some(d) = dec.get(s..s + win) else {
            continue;
        };
        let (xy, yy) = r.iter().zip(d).fold((0.0, 0.0), |(xy, yy), (a, b)| {
            (xy + *a as f64 * *b as f64, yy + *b as f64 * *b as f64)
        });
        let c = xy / yy.sqrt().max(1e-12);
        if c > best.1 {
            best = (l, c);
        }
    }
    best.0
}

/// The M1-04b regression check for one format against the WAV reference (`ref_left`):
/// exactly `frames` long, lag 0 near the start and near the end (so neither delay nor
/// drift remains), and a seek to 5.000 s lands on reference frame 240,000.
pub fn assert_matches_reference(name: &str, pcm: &Pcm, ref_left: &[f32], frames: u64) {
    assert_eq!(pcm.frames_ready(), frames, "{name}: length");
    assert!(pcm.is_complete(), "{name}");
    assert_eq!((pcm.sample_rate(), pcm.channels()), (48_000, 2), "{name}");
    let dec = left(pcm);
    assert_eq!(
        lag(&dec, ref_left, 24_000, 12_000, 1_200),
        0,
        "{name}: start"
    );
    assert_eq!(
        lag(&dec, ref_left, 432_000, 12_000, 1_200),
        0,
        "{name}: end"
    );

    let mut c = slowdown_decode::Cursor::new(pcm.clone());
    c.seek(5.0);
    assert_eq!(c.position(), 240_000, "{name}: seek target");
    let mut after = vec![0.0; 2 * 48_000];
    assert_eq!(
        c.read(&mut after),
        slowdown_decode::ReadStatus::Frames(48_000),
        "{name}"
    );
    let after: Vec<f32> = after.chunks(2).map(|f| f[0]).collect();
    let l = lag(&after, &ref_left[240_000..], 1_000, 12_000, 900);
    assert_eq!(l, 0, "{name}: seek to 5 s");
}
