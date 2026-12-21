// SPDX-License-Identifier: GPL-3.0-or-later
//! The commands the engine accepts and the events it sends back
//! (`docs/research/t3-a2-architecture.md` §2).

use std::path::PathBuf;
use std::sync::Arc;

use lento_decode::{DecodeError, SongInfo};
use lento_dsp::GapLen;
use lento_types::{LoopRegion, Pitch, Quality, RangeWarning, Speed, StemLevel, TempoGrid, Time};

use crate::effects::{ChannelMode, EqSettings, MAX_VOLUME_DB};
use crate::stems::StemTracks;

/// Where the player is. `Empty → Loading → Ready ⇄ Playing ⇄ Paused`, and `Error`
/// when a song failed to load and none is playing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PlayState {
    /// No song.
    Empty,
    /// Opening the first song (or the next one after `Empty` or `Error`).
    Loading,
    /// A song is loaded and stopped.
    Ready,
    /// Playing.
    Playing,
    /// Paused: play resumes at the playhead.
    Paused,
    /// The last load failed and no song is loaded. A new `Load` recovers.
    Error,
}

impl PlayState {
    /// Every state, for tables and tests.
    pub const ALL: [PlayState; 6] = [
        PlayState::Empty,
        PlayState::Loading,
        PlayState::Ready,
        PlayState::Playing,
        PlayState::Paused,
        PlayState::Error,
    ];

    /// True when a song is loaded: `Ready`, `Playing` or `Paused`.
    pub fn has_song(self) -> bool {
        matches!(
            self,
            PlayState::Ready | PlayState::Playing | PlayState::Paused
        )
    }
}

/// The processing settings. Kept in every state, so a front end can set them before it
/// loads a song. Build it with `..Params::default()`: fields may be added.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Params {
    /// Playback speed (`SPEC-PLAY-020`).
    pub speed: Speed,
    /// Pitch shift (`SPEC-PLAY-030`).
    pub pitch: Pitch,
    /// Volume in dB, `-inf` (mute) to [`MAX_VOLUME_DB`] (+12) (`SPEC-PLAY-050`).
    pub volume_db: f32,
    /// Stretch quality (`SPEC-PLAY-040`).
    pub quality: Quality,
    /// Play unprocessed, keeping the settings above (`SPEC-PLAY-041`). Also bypasses
    /// the EQ, not the channel matrix.
    pub bypass: bool,
    /// The graphic EQ (`SPEC-DSP-010`).
    pub eq: EqSettings,
    /// The channel mode (`SPEC-PLAY-052`).
    pub channel_mode: ChannelMode,
    /// Balance, −100 (left only) ..= +100 (right only) (`SPEC-PLAY-051`).
    pub balance: f32,
    /// Mono processing: (L+R)/2 to both ears (`SPEC-PLAY-042`).
    pub mono: bool,
    /// The output limiter; off, the output is hard-clamped to ±1 (`SPEC-DSP-030` AC5).
    pub limiter: bool,
    /// Rewind on stop, 0–99 s (0: off): `Stop` goes this far before the last start point
    /// (`SPEC-PLAY-010` AC3).
    pub rewind_on_stop: f64,
    /// Start delay, 0–30 s of silence before each play starts (`SPEC-LOOP-013` AC1).
    pub start_delay: f64,
    /// Preserve formants when shifting pitch, for vocals (`SPEC-PLAY-030` AC6).
    pub formant: bool,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            speed: Speed::NORMAL,
            pitch: Pitch::ZERO,
            volume_db: 0.0,
            quality: Quality::default(),
            bypass: false,
            eq: EqSettings::default(),
            channel_mode: ChannelMode::Stereo,
            balance: 0.0,
            mono: false,
            limiter: true,
            rewind_on_stop: 0.0,
            start_delay: 0.0,
            formant: false,
        }
    }
}

/// The loop settings (`SPEC-LOOP-001`), echoed by [`Event::LoopChanged`]. A new song
/// clears the region and the grid (they belong to a song); the crossfade, pre-roll, gap
/// and count-in are practice settings and are kept.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct LoopSettings {
    /// A and B, kept while looping is off (AC4).
    pub region: Option<LoopRegion>,
    /// Looping on: playback that reaches B continues at A (AC5).
    pub enabled: bool,
    /// The wrap crossfade in ms, 5–20 (`SPEC-LOOP-002` AC1).
    pub crossfade_ms: f64,
    /// The song's beat grid, if set: the beat length (60 / BPM) of gaps in beats and the
    /// count-in, which are off without one.
    pub grid: Option<TempoGrid>,
    /// Seconds of song played before A when playback starts at the loop, 0–10
    /// (`SPEC-LOOP-010`).
    pub pre_roll: f64,
    /// Each wrap goes to A − pre-roll instead of A (`SPEC-LOOP-010` AC2).
    pub pre_roll_every_pass: bool,
    /// Silence between passes, if any (`SPEC-LOOP-011`, `SPEC-LOOP-032`).
    pub gap: Option<GapLen>,
    /// Count-in clicks before the loop, 0–8 (0: off) (`SPEC-LOOP-012`).
    pub count_in: u8,
    /// The count-in plays before every pass, inside the gap (`SPEC-LOOP-012` AC3).
    pub count_in_every_pass: bool,
    /// Passes to play, 1–999, then stop at B; `None`: loop forever (`SPEC-LOOP-013` AC2).
    pub count: Option<u32>,
}

impl Default for LoopSettings {
    fn default() -> Self {
        Self {
            region: None,
            enabled: false,
            crossfade_ms: lento_dsp::loop_reader::LOOP_XFADE_MS,
            grid: None,
            pre_roll: 0.0,
            pre_roll_every_pass: false,
            gap: None,
            count_in: 0,
            count_in_every_pass: false,
            count: None,
        }
    }
}

/// The speed trainer's settings (`SPEC-TRAIN-001` AC1). Defaults: 60% to 100%, 5 points
/// every 2 passes.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct TrainerSettings {
    /// The speed of the first passes.
    pub start: Speed,
    /// The speed it moves to and then keeps; below `start` it ramps down (AC4, AC5).
    pub target: Speed,
    /// Percentage points per step, 0.1–50 (clamped when used).
    pub step: f64,
    /// Completed passes per step, 1–99 (clamped when used).
    pub every: u32,
}

impl Default for TrainerSettings {
    fn default() -> Self {
        Self::new(Speed::from_tenths(600).value, Speed::NORMAL, 5.0, 2)
    }
}

impl TrainerSettings {
    /// Settings from `start` to `target`, `step` points every `every` passes.
    pub fn new(start: Speed, target: Speed, step: f64, every: u32) -> Self {
        Self {
            start,
            target,
            step,
            every,
        }
    }

    /// The speed in tenths of a percent after `passes` completed passes: one step per
    /// `every` passes towards the target, never past it (AC3). `rt-critical`.
    pub(crate) fn tenths_after(&self, passes: u32) -> i32 {
        let step = (self.step * 10.0).round().clamp(1.0, 500.0) as i64;
        let steps = i64::from(passes / self.every.clamp(1, 99));
        let (s, t) = (
            i64::from(self.start.tenths()),
            i64::from(self.target.tenths()),
        );
        (s + (steps * step).min((t - s).abs()) * (t - s).signum()) as i32
    }

    /// The speed after `passes` completed passes (AC3, AC4, AC8).
    pub fn speed_after(&self, passes: u32) -> Speed {
        Speed::from_tenths(self.tenths_after(passes)).value
    }

    pub(crate) fn progress(&self, passes: u32, running: bool) -> TrainerProgress {
        let (s, t) = (self.start.tenths(), self.target.tenths());
        let now = self.tenths_after(passes);
        TrainerProgress {
            settings: *self,
            running,
            speed: self.speed_after(passes),
            passes,
            pass_in_step: passes % self.every.clamp(1, 99) + 1,
            progress: if s == t {
                1.0
            } else {
                (now - s) as f32 / (t - s) as f32
            },
        }
    }
}

/// Where the trainer is, sent as [`Event::Trainer`] (`SPEC-TRAIN-001` AC6).
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct TrainerProgress {
    /// Its settings.
    pub settings: TrainerSettings,
    /// False once stopped (`StopTrainer`, a manual speed change, a new song).
    pub running: bool,
    /// The speed of the pass now playing.
    pub speed: Speed,
    /// Passes completed since the start.
    pub passes: u32,
    /// The pass now playing within its step, `1..=every` ("pass 1/2").
    pub pass_in_step: u32,
    /// 0.0 at the start speed to 1.0 at the target.
    pub progress: f32,
}

/// Clamps a volume to `-inf..=MAX_VOLUME_DB`; NaN gives 0 dB. Warns when the value changed.
pub(crate) fn clamp_volume(db: f32) -> (f32, Option<RangeWarning>) {
    let used = if db.is_nan() {
        0.0
    } else {
        db.min(MAX_VOLUME_DB)
    };
    let warning = (db.is_nan() || used != db).then(|| RangeWarning {
        what: "volume",
        requested: format!("{db} dB"),
        used: format!("{used} dB"),
    });
    (used, warning)
}

/// A request to the engine. Sending never blocks; the engine answers with [`Event`]s.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Command {
    /// Open a song. Accepted in every state; it replaces a load still in flight
    /// (`SPEC-PLAY-001` AC7). A loaded song keeps playing until the new one has decoded
    /// audio, and keeps playing if it fails (AC4).
    Load {
        /// The file.
        path: PathBuf,
    },
    /// Close the song (or cancel the load) and go to `Empty`.
    Unload,
    /// Start playing at the playhead (`SPEC-PLAY-010` AC1).
    Play,
    /// Pause, keeping the playhead.
    Pause,
    /// Pause and return to the last start point (`SPEC-PLAY-010` AC2), going to `Ready`.
    Stop,
    /// Play when stopped or paused, pause when playing.
    TogglePlay,
    /// Move the playhead, clamped to the song (`SPEC-PLAY-011`).
    Seek {
        /// Source time.
        pos: Time,
    },
    /// Move the playhead by a signed number of seconds, clamped to the song.
    Nudge {
        /// Seconds of source time, negative to go back.
        delta: f64,
    },
    /// Speed as a ratio (`1.0` = 100%), clamped to 20%–200%.
    SetSpeed(f64),
    /// Pitch shift, `100 × semitones + cents`, clamped to ±1250 cents.
    SetPitch {
        /// Whole semitones.
        semitones: i32,
        /// Cents.
        cents: i32,
    },
    /// Volume in dB, clamped to `-inf..=+12` (above 0 dB the limiter holds the peaks).
    SetVolume(f32),
    /// Stretch quality.
    SetQuality(Quality),
    /// Process bypass on or off.
    SetBypass(bool),
    /// One EQ band (0 = 31.5 Hz … 9 = 16 kHz) in dB, clamped to ±12 and rounded to
    /// 0.5 dB; a band past the last is rejected. Ramped over 20 ms (`SPEC-DSP-002`).
    SetEq {
        /// Band index, below [`crate::EQ_BANDS`].
        band: usize,
        /// Gain in dB.
        db: f32,
    },
    /// All EQ bands and the preamp at once (a preset, a session or a loop's settings).
    SetEqBands {
        /// Band gains in dB, as [`Command::SetEq`].
        bands: [f32; crate::EQ_BANDS],
        /// Preamp in dB, as [`Command::SetEqPreamp`].
        preamp_db: f32,
    },
    /// The EQ preamp in dB, clamped to −12..=+6 and rounded to 0.5 dB.
    SetEqPreamp(f32),
    /// EQ bypass on or off, keeping the values (`SPEC-DSP-011`).
    SetEqBypass(bool),
    /// The channel mode (`SPEC-PLAY-052`).
    SetChannelMode(ChannelMode),
    /// Balance, clamped to ±100 (`SPEC-PLAY-051`).
    SetBalance(f32),
    /// Mono processing on or off (`SPEC-PLAY-042`).
    SetMonoProcessing(bool),
    /// The output limiter on or off (`SPEC-DSP-030` AC5).
    SetLimiter(bool),
    /// Rewind on stop in seconds, clamped to 0–99 (0: off) (`SPEC-PLAY-010` AC3).
    SetRewindOnStop(f64),
    /// Start delay in seconds, clamped to 0–30 (`SPEC-LOOP-013` AC1). A seek during the
    /// delay cancels it.
    SetStartDelay(f64),
    /// Loop count: `Some(n)` plays n passes (clamped to 1–999) and pauses at B; `None`
    /// loops forever (`SPEC-LOOP-013` AC2). Counts from the loop start, like the passes.
    SetLoopCount(Option<u32>),
    /// Formant preservation on or off (`SPEC-PLAY-030` AC6; engines without it ignore it).
    SetFormant(bool),
    /// Set A and B (looping turns on), or clear them with `None` (`SPEC-LOOP-001`). While
    /// a loop plays, a changed region applies from the next pass; a B now behind the
    /// playhead wraps at once (`SPEC-LOOP-003` AC4).
    SetLoop(Option<LoopRegion>),
    /// Set A and B, keeping looping on or off as it is (moving or resizing a loop,
    /// SPEC-GUI-010 AC9). Like `SetLoop`, a changed region applies from the next pass.
    SetLoopRegion(LoopRegion),
    /// Looping on or off, keeping A and B.
    SetLooping(bool),
    /// The wrap crossfade in ms, clamped to 5–20.
    SetLoopCrossfade(f64),
    /// The song's tempo grid, or `None`.
    SetTempoGrid(Option<TempoGrid>),
    /// Pre-roll in seconds, clamped to 0–10; with `every_pass` each wrap goes to
    /// A − pre-roll (`SPEC-LOOP-010`). Applies from the next loop start or wrap.
    SetPreRoll {
        /// Seconds of song before A.
        secs: f64,
        /// Also at every wrap.
        every_pass: bool,
    },
    /// Silence between passes (`None`: none), in output seconds (0–10) or in beats of the
    /// tempo grid (0–256), clamped (`SPEC-LOOP-011`, `SPEC-LOOP-032`). From the next wrap.
    SetGap(Option<GapLen>),
    /// Count-in beats, clamped to 0–8 (0: off), at each loop start and with `every_pass`
    /// before every pass (`SPEC-LOOP-012`). Needs a tempo grid for its beat length.
    SetCountIn {
        /// Beats of clicks; the last is one beat before A.
        beats: u8,
        /// Also before every pass, inside the gap.
        every_pass: bool,
    },
    /// Seek to A − pre-roll (clamped to the song start), count in if set, and play. Needs
    /// a loop region; turns looping on.
    PlayFromA,
    /// Seek to where the last play began and play (`SPEC-PLAY-011` AC3).
    PlayFromLastStart,
    /// Start the speed trainer: set the start speed, turn looping on and play from A
    /// (`SPEC-TRAIN-001` AC2). Needs a loop region. Each step lands on a wrap (AC3).
    StartTrainer(TrainerSettings),
    /// Stop the trainer, keeping the current speed. `SetSpeed` also stops it (AC7).
    StopTrainer,
    /// Play a short mono sound (`samples` at `rate` Hz, at most 2 s) once over the music,
    /// as the count-in clicks are mixed: speed, pitch and EQ do not change it; volume and
    /// the limiter apply. The trainer's chime (`SPEC-TRAIN-002` AC4). Ignored unless
    /// playing; a new cue restarts it; a pause, seek or new song cuts it. Never exported.
    PlayCue {
        samples: std::sync::Arc<[f32]>,
        rate: u32,
    },
    /// Play the song's stems mixed (`SPEC-DSP-041`) instead of the song, through the same
    /// chain, from the playhead; the mix starts neutral. They must match the song's rate
    /// and channels (else rejected). A new song or `Unload` drops them.
    LoadStems(StemTracks),
    /// Play the song itself again.
    UnloadStems,
    /// One stem's gain (dB, at most +6, `-inf` silent), mute and solo; changes glide over
    /// 20 ms (`SPEC-DSP-041` AC4). Rejected without stems or for a stem that is not there.
    SetStem {
        /// Index into the loaded stems.
        stem: usize,
        level: StemLevel,
    },
    /// The whole mix, one level per stem (missing ones neutral, extra ones ignored), e.g. a
    /// session's per-song mix or a preset.
    SetStemMix(Vec<StemLevel>),
    /// Stop the engine threads. Later commands are ignored.
    Shutdown,
}

impl Command {
    /// A short name, used in [`EngineWarning::Rejected`].
    pub fn name(&self) -> &'static str {
        match self {
            Command::Load { .. } => "load",
            Command::Unload => "unload",
            Command::Play => "play",
            Command::Pause => "pause",
            Command::Stop => "stop",
            Command::TogglePlay => "toggle-play",
            Command::Seek { .. } => "seek",
            Command::Nudge { .. } => "nudge",
            Command::SetSpeed(_) => "set-speed",
            Command::SetPitch { .. } => "set-pitch",
            Command::SetVolume(_) => "set-volume",
            Command::SetQuality(_) => "set-quality",
            Command::SetBypass(_) => "set-bypass",
            Command::SetEq { .. } => "set-eq",
            Command::SetEqBands { .. } => "set-eq-bands",
            Command::SetEqPreamp(_) => "set-eq-preamp",
            Command::SetEqBypass(_) => "set-eq-bypass",
            Command::SetChannelMode(_) => "set-channel-mode",
            Command::SetBalance(_) => "set-balance",
            Command::SetMonoProcessing(_) => "set-mono-processing",
            Command::SetLimiter(_) => "set-limiter",
            Command::SetRewindOnStop(_) => "set-rewind-on-stop",
            Command::SetStartDelay(_) => "set-start-delay",
            Command::SetLoopCount(_) => "set-loop-count",
            Command::SetFormant(_) => "set-formant",
            Command::SetLoop(_) => "set-loop",
            Command::SetLoopRegion(_) => "set-loop-region",
            Command::SetLooping(_) => "set-looping",
            Command::SetLoopCrossfade(_) => "set-loop-crossfade",
            Command::SetTempoGrid(_) => "set-tempo-grid",
            Command::SetPreRoll { .. } => "set-pre-roll",
            Command::SetGap(_) => "set-gap",
            Command::SetCountIn { .. } => "set-count-in",
            Command::PlayFromA => "play-from-a",
            Command::PlayFromLastStart => "play-from-last-start",
            Command::StartTrainer(_) => "start-trainer",
            Command::StopTrainer => "stop-trainer",
            Command::PlayCue { .. } => "play-cue",
            Command::LoadStems(_) => "load-stems",
            Command::UnloadStems => "unload-stems",
            Command::SetStem { .. } => "set-stem",
            Command::SetStemMix(_) => "set-stem-mix",
            Command::Shutdown => "shutdown",
        }
    }
}

/// Something the engine reports. Events arrive in the order things happened.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum Event {
    /// The state changed.
    StateChanged(PlayState),
    /// A `Load` was accepted and the file is being opened. The current song, if any,
    /// keeps playing until the new one has decoded audio.
    LoadStarted {
        /// The file.
        path: PathBuf,
    },
    /// The new song is open and playable; decoding goes on in the background
    /// (`SPEC-PLAY-001` AC3). Followed by `StateChanged(Ready)`.
    Loaded {
        /// What the file says about itself (`SPEC-PLAY-003`).
        info: SongInfo,
    },
    /// Decoding progress of the current song.
    LoadProgress {
        /// Frames decoded so far.
        frames: u64,
        /// Fraction done, if the length is known.
        fraction: Option<f32>,
    },
    /// The whole song is decoded; `duration` is now exact.
    Decoded {
        /// The song length.
        duration: Time,
    },
    /// The playhead moved by a seek, nudge or stop.
    Position {
        /// Source time.
        pos: Time,
    },
    /// The settings now in use, after clamping. Sent after every parameter command.
    ParamsChanged(Params),
    /// The loop settings now in use. Sent after every loop command.
    LoopChanged(LoopSettings),
    /// Playback wrapped from B to A, as heard (`SPEC-LOOP-002` AC5).
    LoopWrapped {
        /// Wraps since the loop started (it was set, turned on, or a seek or play from A
        /// began it): the first wrap is 1.
        pass: u32,
    },
    /// The song played to its end with the loop off and playback paused there, once per
    /// end (`SPEC-PLAY-010` AC4). A front end with a playlist loads the next song.
    SongEnded,
    /// The trainer started, stopped, or heard a pass (`SPEC-TRAIN-001` AC6).
    Trainer(TrainerProgress),
    /// The output had underruns (device xruns, or the render-ahead ring running dry).
    Xrun {
        /// How many, at least 1.
        count: u32,
    },
    /// The output moved to another device and keeps playing.
    DeviceChanged,
    /// The output device is gone; playback paused. Sent once per loss, however many
    /// times the backend reports it.
    DeviceLost,
    /// Something the user should know, that changed nothing or was corrected.
    Warning(EngineWarning),
    /// An operation failed.
    Error(EngineError),
}

/// A non-fatal report.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub enum EngineWarning {
    /// The command does not apply in this state and was ignored.
    Rejected {
        /// [`Command::name`].
        command: &'static str,
        /// The state it arrived in.
        state: PlayState,
    },
    /// A value was out of range and clamped; [`Event::ParamsChanged`] has the result.
    Clamped(RangeWarning),
    /// A `Load` failed while a song was loaded; that song keeps playing
    /// (`SPEC-PLAY-001` AC4). With no song loaded, a failed load is an [`Event::Error`].
    LoadFailed(EngineError),
    /// The current song stopped decoding partway. The decoded part stays playable and
    /// the song now ends at `at`.
    Truncated {
        /// The new end of the song.
        at: Time,
        /// Why decoding stopped.
        error: EngineError,
    },
}

/// A failure, reported as [`Event::Error`] and never as a panic.
#[derive(Debug, Clone, thiserror::Error)]
#[non_exhaustive]
pub enum EngineError {
    /// The song could not be opened or decoded (`SPEC-PLAY-001` AC4).
    #[error(transparent)]
    Decode(Arc<DecodeError>),
    /// The audio output failed.
    #[error("audio output: {0}")]
    Output(String),
    /// An engine thread could not be started.
    #[error("could not start the {0} thread")]
    Thread(&'static str),
    /// Stems that cannot be played (`StemTracks::new`).
    #[error("stems: {0}")]
    Stems(&'static str),
}

impl From<DecodeError> for EngineError {
    fn from(e: DecodeError) -> Self {
        EngineError::Decode(Arc::new(e))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `SPEC-TRAIN-001` AC1 defaults and ranges, AC3 never past the target, AC4 down, AC6
    /// progress.
    #[test]
    fn trainer_settings_step_towards_the_target() {
        let pct = |p| Speed::from_percent(p).value;
        let d = TrainerSettings::default();
        assert_eq!(
            (d.start, d.target, d.step, d.every),
            (pct(60.0), pct(100.0), 5.0, 2)
        );
        let tenths = |t: &TrainerSettings, n| t.speed_after(n).tenths();
        // A step of 0.01 is 0.1 points; 80 is 50; every 0 is 1, 200 is 99.
        let tiny = TrainerSettings::new(pct(60.0), pct(100.0), 0.01, 0);
        assert_eq!([tenths(&tiny, 1), tenths(&tiny, 2)], [601, 602]);
        let huge = TrainerSettings::new(pct(30.0), pct(200.0), 80.0, 200);
        assert_eq!([98, 99, 198].map(|n| tenths(&huge, n)), [300, 800, 1300]);
        // 60 → 73 by 5: 65, 70, then 73 (not 75); down 80 → 71 by 4: 76, 72, 71.
        let up = TrainerSettings::new(pct(60.0), pct(73.0), 5.0, 1);
        assert_eq!([1, 2, 3, 50].map(|n| tenths(&up, n)), [650, 700, 730, 730]);
        let down = TrainerSettings::new(pct(80.0), pct(71.0), 4.0, 1);
        assert_eq!(
            [1, 2, 3, 50].map(|n| tenths(&down, n)),
            [760, 720, 710, 710]
        );
        let p = d.progress(3, true);
        assert_eq!((p.speed, p.pass_in_step, p.progress), (pct(65.0), 2, 0.125));
        assert_eq!(d.progress(u32::MAX, true).progress, 1.0);
        assert_eq!(up.progress(0, true).progress, 0.0);
    }
}
