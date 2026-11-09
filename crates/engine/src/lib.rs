// SPDX-License-Identifier: GPL-3.0-or-later
//! Player engine: state machine, command/event bus, real-time threads.
//!
//! Front ends drive the engine with [`Command`]s and read [`Event`]s back over channels
//! (`docs/research/t3-a2-architecture.md` §2, §4). The audio side sits behind the
//! [`Playback`] trait; [`NoAudio`] stands in until M1-09b.

mod api;
mod playback;
mod snapshot;

pub use api::{Command, EngineError, EngineWarning, Event, Params, PlayState};
pub use playback::{NoAudio, Playback, PlaybackEvent};
pub use snapshot::PlayerSnapshot;
