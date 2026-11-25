// SPDX-License-Identifier: GPL-3.0-or-later
//! The latest player state, readable from any thread without locks.
//!
//! A sequence lock over atomics: the control thread is the only writer; readers retry
//! while a write is in progress, so a snapshot is always consistent and a reader never
//! blocks the writer.

use std::sync::atomic::{
    AtomicBool, AtomicI16, AtomicU8, AtomicU16, AtomicU32, AtomicU64, Ordering, fence,
};

use lento_types::{Pitch, Quality, Speed, Time};

use crate::effects::{self, EqSettings};
use crate::{EQ_BANDS, Params, PlayState};

/// A consistent copy of the player state; see [`crate::Engine::snapshot`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerSnapshot {
    /// The state.
    pub state: PlayState,
    /// True while a `Load` is opening a file (also when a song is still playing).
    pub loading: bool,
    /// The settings in use.
    pub params: Params,
    /// The playhead, refreshed about every 10 ms while a song is loaded.
    pub position: Time,
    /// The current song's length (the container's figure until decoding ends).
    pub duration: Option<Time>,
    /// Counts songs loaded since start; 0 before the first.
    pub song: u64,
    /// The limiter's gain reduction in dB (≥ 0): the peak of the audio rendered lately,
    /// falling 20 dB/s (`SPEC-DSP-030` AC4). Rendered about 50 ms before it is heard.
    pub limiter_gr_db: f32,
}

impl PlayerSnapshot {
    /// The clip light: the limiter reduces gain by more than 6 dB (`SPEC-DSP-030` AC4).
    pub fn clipping(&self) -> bool {
        self.limiter_gr_db > crate::CLIP_INDICATOR_DB
    }
}

impl Default for PlayerSnapshot {
    fn default() -> Self {
        Self {
            state: PlayState::Empty,
            loading: false,
            params: Params::default(),
            position: Time::ZERO,
            duration: None,
            song: 0,
            limiter_gr_db: 0.0,
        }
    }
}

/// The shared cells behind [`PlayerSnapshot`].
#[derive(Debug, Default)]
pub(crate) struct SnapshotCell {
    seq: AtomicU64,
    state: AtomicU8,
    loading: AtomicBool,
    speed: AtomicU16,
    pitch: AtomicI16,
    volume: AtomicU32,
    quality: AtomicU8,
    bypass: AtomicBool,
    position: AtomicU64,
    duration: AtomicU64,
    song: AtomicU64,
    eq: [AtomicU32; EQ_BANDS],
    preamp: AtomicU32,
    eq_bypass: AtomicBool,
    mode: AtomicU8,
    balance: AtomicU32,
    mono: AtomicBool,
    limiter: AtomicBool,
    gr: AtomicU32,
    rewind: AtomicU64,
    delay: AtomicU64,
    formant: AtomicBool,
}

impl SnapshotCell {
    /// A cell holding `s`.
    pub(crate) fn new(s: &PlayerSnapshot) -> Self {
        let cell = Self::default();
        cell.store(s);
        cell
    }

    /// Publish `s`. Only one thread (the control thread) may call this.
    pub(crate) fn store(&self, s: &PlayerSnapshot) {
        let r = Ordering::Relaxed;
        let seq = self.seq.load(r);
        self.seq.store(seq.wrapping_add(1), r);
        fence(Ordering::Release);
        let state = PlayState::ALL.iter().position(|&x| x == s.state);
        self.state.store(state.unwrap_or(0) as u8, r);
        self.loading.store(s.loading, r);
        self.speed.store(s.params.speed.tenths() as u16, r);
        self.pitch.store(s.params.pitch.total_cents() as i16, r);
        self.volume.store(s.params.volume_db.to_bits(), r);
        let quality = Quality::ALL.iter().position(|&q| q == s.params.quality);
        self.quality.store(quality.unwrap_or(0) as u8, r);
        self.bypass.store(s.params.bypass, r);
        self.position.store(s.position.secs().to_bits(), r);
        let duration = s.duration.map_or(f64::NAN, Time::secs);
        self.duration.store(duration.to_bits(), r);
        self.song.store(s.song, r);
        let p = &s.params;
        for (a, b) in self.eq.iter().zip(p.eq.bands) {
            a.store(b.to_bits(), r);
        }
        self.preamp.store(p.eq.preamp_db.to_bits(), r);
        self.eq_bypass.store(p.eq.bypass, r);
        self.mode.store(effects::mode_index(p.channel_mode), r);
        self.balance.store(p.balance.to_bits(), r);
        self.mono.store(p.mono, r);
        self.limiter.store(p.limiter, r);
        self.gr.store(s.limiter_gr_db.to_bits(), r);
        self.rewind.store(p.rewind_on_stop.to_bits(), r);
        self.delay.store(p.start_delay.to_bits(), r);
        self.formant.store(p.formant, r);
        self.seq.store(seq.wrapping_add(2), Ordering::Release);
    }

    /// Read a consistent snapshot. Lock-free: retries only while a store is in progress,
    /// with no bound on the retries.
    pub(crate) fn load(&self) -> PlayerSnapshot {
        loop {
            if let Some(s) = self.try_load(64) {
                return s;
            }
            std::thread::yield_now();
        }
    }

    /// Like [`Self::load`], but gives up with `None` after `attempts` tries that each
    /// overlapped a store.
    pub(crate) fn try_load(&self, attempts: u32) -> Option<PlayerSnapshot> {
        let r = Ordering::Relaxed;
        for _ in 0..attempts {
            let before = self.seq.load(Ordering::Acquire);
            if before % 2 == 1 {
                std::hint::spin_loop();
                continue;
            }
            let state = self.state.load(r);
            let loading = self.loading.load(r);
            let speed = self.speed.load(r);
            let pitch = self.pitch.load(r);
            let volume = self.volume.load(r);
            let quality = self.quality.load(r);
            let bypass = self.bypass.load(r);
            let position = self.position.load(r);
            let duration = f64::from_bits(self.duration.load(r));
            let song = self.song.load(r);
            let eq = EqSettings {
                bands: std::array::from_fn(|i| f32::from_bits(self.eq[i].load(r))),
                preamp_db: f32::from_bits(self.preamp.load(r)),
                bypass: self.eq_bypass.load(r),
            };
            let mode = effects::mode_at(self.mode.load(r));
            let balance = f32::from_bits(self.balance.load(r));
            let (mono, limiter) = (self.mono.load(r), self.limiter.load(r));
            let gr = f32::from_bits(self.gr.load(r));
            let rewind_on_stop = f64::from_bits(self.rewind.load(r));
            let start_delay = f64::from_bits(self.delay.load(r));
            let formant = self.formant.load(r);
            fence(Ordering::Acquire);
            if self.seq.load(r) != before {
                continue;
            }
            return Some(PlayerSnapshot {
                state: PlayState::ALL[usize::from(state).min(PlayState::ALL.len() - 1)],
                loading,
                params: Params {
                    speed: Speed::from_tenths(i32::from(speed)).value,
                    pitch: Pitch::from_cents(i32::from(pitch)).value,
                    volume_db: f32::from_bits(volume),
                    quality: Quality::ALL[usize::from(quality).min(Quality::ALL.len() - 1)],
                    bypass,
                    eq,
                    channel_mode: mode,
                    balance,
                    mono,
                    limiter,
                    rewind_on_stop,
                    start_delay,
                    formant,
                },
                position: Time::from_secs(f64::from_bits(position)),
                duration: (!duration.is_nan()).then(|| Time::from_secs(duration)),
                song,
                limiter_gr_db: gr,
            });
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_every_field() {
        let s = PlayerSnapshot {
            state: PlayState::Paused,
            loading: true,
            params: Params {
                speed: Speed::from_tenths(755).value,
                pitch: Pitch::from_cents(-215).value,
                volume_db: f32::NEG_INFINITY,
                quality: Quality::Fast,
                bypass: true,
                eq: EqSettings {
                    bands: [1.5, -2.0, 0.0, 3.0, 0.5, -12.0, 12.0, 0.0, 4.5, -0.5],
                    preamp_db: -3.5,
                    bypass: true,
                },
                channel_mode: crate::ChannelMode::Invert,
                balance: -42.5,
                mono: true,
                limiter: false,
                rewind_on_stop: 5.5,
                start_delay: 30.0,
                formant: true,
            },
            position: Time::from_secs(12.5),
            duration: Some(Time::from_secs(300.0)),
            song: 7,
            limiter_gr_db: 7.25,
        };
        let cell = SnapshotCell::new(&PlayerSnapshot::default());
        assert_eq!(cell.load(), PlayerSnapshot::default());
        cell.store(&s);
        assert_eq!(cell.load(), s);
        assert!(s.clipping() && !PlayerSnapshot::default().clipping());
        assert_eq!(cell.try_load(1), Some(s));
        assert_eq!(cell.try_load(0), None);
    }

    /// A reader racing the writer only ever sees whole snapshots.
    #[test]
    fn readers_never_see_torn_writes() {
        let cell = std::sync::Arc::new(SnapshotCell::default());
        let writer = {
            let cell = cell.clone();
            std::thread::spawn(move || {
                for i in 0..20_000u64 {
                    let t = Time::from_secs(i as f64);
                    let s = PlayerSnapshot {
                        position: t,
                        duration: Some(t),
                        song: i,
                        ..PlayerSnapshot::default()
                    };
                    cell.store(&s);
                }
            })
        };
        while !writer.is_finished() {
            let s = cell.load();
            assert_eq!(s.duration, Some(s.position));
            assert_eq!(s.position.secs(), s.song as f64);
        }
        writer.join().expect("writer");
    }
}
