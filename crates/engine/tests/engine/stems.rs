// SPDX-License-Identifier: GPL-3.0-or-later
//! Stem commands (`SPEC-DSP-041`, M5-07): `LoadStems` needs a song with the same rate and
//! channels and takes the stems once; mixer commands are checked against the stem count
//! (any count: the fake separator's 3 and 5) and gains clamped to +6 dB. What the audio
//! does is tested in `src/audio/stems_tests.rs`.
#![allow(clippy::unwrap_used)]

use std::sync::atomic::AtomicBool;

use lento_engine::{Command, StemLevel, StemTracks};
use lento_stems::{FakeSeparator, StemSeparator};

use crate::common::{Harness, song};

fn tracks(pcm: &lento_engine::Pcm, n: usize) -> StemTracks {
    let stems = FakeSeparator::new(n).separate(pcm, &|_| {}, &AtomicBool::new(false));
    let stems = stems.unwrap();
    let refs: Vec<&[f32]> = stems.iter().map(|s| s.pcm.samples.as_slice()).collect();
    StemTracks::new(&refs, pcm.sample_rate(), pcm.channels()).unwrap()
}

fn gain(gain_db: f32) -> StemLevel {
    StemLevel {
        gain_db,
        ..StemLevel::default()
    }
}

#[test]
fn stem_commands_check_the_song_and_the_stem_count() {
    if song().is_none() {
        return;
    }
    let h = Harness::new();
    let none = StemTracks::new(&[&[0.0; 64]], 44_100, 2).unwrap();
    assert_eq!(h.run(Command::LoadStems(none), 1), ["Rejected load-stems"]);
    let set = |stem| Command::SetStem {
        stem,
        level: gain(-3.0),
    };
    assert_eq!(h.run(set(0), 1), ["Rejected set-stem"]);
    h.load_song();
    let pcm = h.engine.song_pcm().unwrap();
    let (rate, ch) = (pcm.sample_rate(), pcm.channels());
    let other_rate = StemTracks::new(&[&[0.0; 64]], rate + 1, ch).unwrap();
    assert_eq!(
        h.run(Command::LoadStems(other_rate), 1),
        ["Rejected load-stems"]
    );
    for n in [3, 5] {
        let t = tracks(&pcm, n);
        assert_eq!(t.len(), n);
        assert!(h.run(Command::LoadStems(t.clone()), 0).is_empty());
        // Taken by the first load.
        assert_eq!(h.run(Command::LoadStems(t), 1), ["Rejected load-stems"]);
        assert!(h.run(set(n - 1), 0).is_empty());
        assert_eq!(h.run(set(n), 1), ["Rejected set-stem"]);
        let loud = Command::SetStem {
            stem: 0,
            level: gain(12.0),
        };
        assert_eq!(h.run(loud, 1), ["Clamped stem gain"]);
        let mix = Command::SetStemMix(vec![gain(f32::NEG_INFINITY); n + 1]);
        assert!(h.run(mix, 0).is_empty());
    }
    assert!(h.run(Command::UnloadStems, 0).is_empty());
    assert_eq!(h.run(set(0), 1), ["Rejected set-stem"]);
    assert_eq!(
        h.run(Command::SetStemMix(vec![gain(0.0)]), 1),
        ["Rejected set-stem-mix"]
    );
}
