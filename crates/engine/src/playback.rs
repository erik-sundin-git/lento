// SPDX-License-Identifier: GPL-3.0-or-later
//! The seam between the control thread and the audio side.
//!
//! The control thread owns the state machine and drives a [`Playback`]. M1-09b implements it
//! with the render-ahead DSP thread and an `audio-out` stream; [`NoAudio`] stands in until
//! then and in tests. Every method is called on the control thread only, never on a
//! real-time thread, and must not block for long.

use lento_decode::Pcm;
use lento_types::{Speed, StemLevel, Time};

use crate::{EngineError, LoopSettings, Params, StemTracks, TrainerSettings};

/// Something the audio side noticed, drained by the control thread with
/// [`Playback::poll_event`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum PlaybackEvent {
    /// Underruns, coalesced.
    Xrun {
        /// How many, at least 1.
        count: u32,
    },
    /// The output moved to another device and keeps running.
    DeviceChanged,
    /// The output device is gone. The backend's watchdog and the host may both report the
    /// same loss; the engine handles repeats (M1 review follow-up).
    DeviceLost,
    /// The trainer was stopped after the audio side had already applied a step not yet
    /// heard; it keeps that speed (`SPEC-TRAIN-001` AC7), which the engine adopts.
    TrainerStopped {
        /// The speed kept.
        speed: Speed,
    },
    /// Playback reached the end of the song with the loop off (`SPEC-PLAY-010` AC4).
    EndOfSong,
    /// The loop count's last pass reached B; output stopped there (`SPEC-LOOP-013` AC2).
    LoopDone,
    /// Loop wraps heard since the last report.
    LoopWrapped {
        /// How many, at least 1.
        count: u32,
    },
}

/// The audio side, as the control thread sees it.
pub trait Playback: Send + 'static {
    /// Use `pcm` as the song, stopped at time 0. It may still be decoding; frames beyond
    /// [`Pcm::frames_ready`] arrive later. On error the previous song, if any, must stay
    /// attached and unchanged: the engine keeps playing it (`SPEC-PLAY-001` AC4).
    fn attach(&mut self, pcm: Pcm) -> Result<(), EngineError>;
    /// Drop the song and stop.
    fn detach(&mut self);
    /// Start or resume output at the playhead.
    fn play(&mut self) -> Result<(), EngineError>;
    /// Stop output, keeping the playhead.
    fn pause(&mut self);
    /// Move the playhead. `pos` is already clamped to the song.
    fn seek(&mut self, pos: Time);
    /// Start the loop: move the playhead to `pos` (A − pre-roll, clamped to the song) and
    /// play the count-in, if one is set, before A (`SPEC-LOOP-010` AC2, `SPEC-LOOP-012`
    /// AC3). The default is a plain [`Playback::seek`].
    fn seek_loop_start(&mut self, pos: Time) {
        self.seek(pos);
    }
    /// Apply new settings (already clamped).
    fn set_params(&mut self, params: &Params);
    /// The playhead: what the listener hears now (`SPEC-PLAY-012`).
    fn position(&self) -> Time;
    /// The next pending event, if any. Called about every 10 ms while a song is loaded,
    /// or while [`Playback::wants_poll`] is true.
    fn poll_event(&mut self) -> Option<PlaybackEvent>;
    /// True while the audio side needs [`Playback::poll_event`] even with no song loaded,
    /// for example while an output stream is open or background work is in flight, so
    /// that device events are not reported late. The default is `false`.
    fn wants_poll(&self) -> bool {
        false
    }
    /// Loop the playhead between A and B while `enabled` (with a region), with these
    /// crossfade, pre-roll, gap and count-in settings (already clamped). A change applies
    /// from the next pass (`SPEC-LOOP-003` AC4). The default ignores it.
    fn set_loop(&mut self, _settings: &LoopSettings) {}
    /// Run the speed trainer (`None`: stop it) from the next seek on, stepping the speed
    /// exactly at the wraps. The default ignores it: the speed then follows `set_params`,
    /// which the engine calls as each wrap is heard.
    fn set_trainer(&mut self, _trainer: Option<TrainerSettings>) {}

    /// Stop the trainer for an explicit speed that follows with `set_params`: unlike
    /// `set_trainer(None)`, a step already rendered is dropped, even when the new speed equals
    /// the old one.
    fn cancel_trainer(&mut self) {
        self.set_trainer(None);
    }

    /// Mix a short mono cue (`samples` at `rate` Hz) into the output once, as the count-in
    /// clicks are mixed: after the stretcher, before volume and the limiter. Ignored unless
    /// playing; a new cue restarts; a pause, seek or new song cuts it.
    fn play_cue(&mut self, _samples: &[f32], _rate: u32) {}

    /// The limiter's highest gain reduction in dB (≥ 0) since the last call
    /// (`SPEC-DSP-030` AC4). The default is 0.
    fn take_gain_reduction_db(&mut self) -> f32 {
        0.0
    }

    /// Play the mix of `stems` (taken from them) instead of the song, or the song again
    /// (`None`), from the playhead (`SPEC-DSP-041`). They match the song's rate and
    /// channels. `attach` and `detach` drop them. The default ignores it.
    fn set_stems(&mut self, _stems: Option<&StemTracks>) {}

    /// The stem mix: one level per loaded stem, gains already clamped. Changes glide.
    /// The default ignores it.
    fn set_stem_mix(&mut self, _levels: &[StemLevel]) {}
}

/// A [`Playback`] with no audio: it only remembers the playhead. Used until M1-09b and for
/// state-machine tests.
#[derive(Debug, Default)]
pub struct NoAudio {
    pos: Time,
}

impl Playback for NoAudio {
    fn attach(&mut self, _pcm: Pcm) -> Result<(), EngineError> {
        self.pos = Time::ZERO;
        Ok(())
    }

    fn detach(&mut self) {
        self.pos = Time::ZERO;
    }

    fn play(&mut self) -> Result<(), EngineError> {
        Ok(())
    }

    fn pause(&mut self) {}

    fn seek(&mut self, pos: Time) {
        self.pos = pos;
    }

    fn set_params(&mut self, _params: &Params) {}

    fn position(&self) -> Time {
        self.pos
    }

    fn poll_event(&mut self) -> Option<PlaybackEvent> {
        None
    }
}
