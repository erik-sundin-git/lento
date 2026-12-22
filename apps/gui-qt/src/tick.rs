// SPDX-License-Identifier: GPL-3.0-or-later
//! The frame tick (qt6-rewrite-plan section 4): what drives it and what each tick hands to
//! QML. Plain Rust, no Qt: the `PlayerModel` wrapper only copies [`Changed`] fields out.
//!
//! Driving: every rendered frame while playing or dragging, else a 30 Hz timer. QML runs the
//! frame side with a `FrameAnimation` (ADR 0012 rule; it advances with the window's frame
//! swaps, and unlike a `frameSwapped` connection it calls back on the GUI thread, not the
//! render thread) and the idle side with a `Timer` of [`IDLE_INTERVAL_MS`]; both call
//! `PlayerModel.tick()`, and `frameDriven` picks which one runs.

/// The idle timer's period: 30 Hz.
pub const IDLE_INTERVAL_MS: i32 = 33;

/// Picks the tick source.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct FrameTick {
    /// A pointer drag is in progress (waveform, handles); set from QML.
    pub dragging: bool,
}

impl FrameTick {
    /// True: tick on every frame; false: on the idle timer.
    pub fn frame_driven(self, playing: bool) -> bool {
        playing || self.dragging
    }
}

/// What QML shows, as of the last tick. Loop edges are -1 without a loop.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Shown {
    pub state: String,
    pub playing: bool,
    pub position: f64,
    pub duration: f64,
    /// Percent.
    pub speed: f64,
    /// Semitones (cents / 100).
    pub pitch: f64,
    pub loop_a: f64,
    pub loop_b: f64,
    pub loop_on: bool,
    pub status: String,
    pub frame_driven: bool,
    /// Q24: grid tempo, 0 without a grid.
    pub bpm: f64,
}

/// One bit per [`Shown`] field that changed in a tick.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Changed(pub u16);

impl Changed {
    pub const STATE: u16 = 1;
    pub const PLAYING: u16 = 1 << 1;
    pub const POSITION: u16 = 1 << 2;
    pub const DURATION: u16 = 1 << 3;
    pub const SPEED: u16 = 1 << 4;
    pub const PITCH: u16 = 1 << 5;
    pub const LOOP_A: u16 = 1 << 6;
    pub const LOOP_B: u16 = 1 << 7;
    pub const LOOP_ON: u16 = 1 << 8;
    pub const STATUS: u16 = 1 << 9;
    pub const FRAME_DRIVEN: u16 = 1 << 10;
    pub const BPM: u16 = 1 << 11;

    pub fn has(self, bit: u16) -> bool {
        self.0 & bit != 0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The fields of `new` that differ from `old`.
    pub fn between(old: &Shown, new: &Shown) -> Self {
        let mut c = 0;
        let mut f = |differs: bool, bit: u16| {
            if differs {
                c |= bit;
            }
        };
        f(old.state != new.state, Self::STATE);
        f(old.playing != new.playing, Self::PLAYING);
        f(old.position != new.position, Self::POSITION);
        f(old.duration != new.duration, Self::DURATION);
        f(old.speed != new.speed, Self::SPEED);
        f(old.pitch != new.pitch, Self::PITCH);
        f(old.loop_a != new.loop_a, Self::LOOP_A);
        f(old.loop_b != new.loop_b, Self::LOOP_B);
        f(old.loop_on != new.loop_on, Self::LOOP_ON);
        f(old.status != new.status, Self::STATUS);
        f(old.frame_driven != new.frame_driven, Self::FRAME_DRIVEN);
        f(old.bpm != new.bpm, Self::BPM);
        Changed(c)
    }
}
