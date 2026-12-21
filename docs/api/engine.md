# `lento-engine` context pack

The player engine. Front ends send `Command`s and read `Event`s; a control thread owns the
state machine. Live audio is `AudioPlayback` (M1-09b) behind the `Playback` seam.

## Summary
The player engine: front ends send `Command`s and read `Event`s; a control thread owns the state machine. Live audio is `AudioPlayback` behind the `Playback` seam.
- `Engine::live(cfg, device)` (cpal), `Engine::new(cfg)` (no sound), `Engine::with_playback(cfg, impl Playback)` (tests: `AudioPlayback::new(NullOutput::new(clock))`); each returns `(Engine, Receiver<Event>)`.
- `engine.send(Command)` never blocks. `engine.snapshot()` / `try_snapshot()` read a lock-free `PlayerSnapshot` (not for RT threads). `engine.song_pcm()` takes a short lock.
- `Command` covers load/play/seek, speed/pitch/volume, EQ, channel mode, loops, pre-roll, gap, count-in, trainer, cue; `Event` echoes state, params, loops, position, warnings and errors.
- `Params` and `EngineConfig`: build with `..Params::default()` (fields get added).
- `probe(path)` reads a file's properties; `start_decode(path)` is for offline front ends.
- Re-exports so front ends need no other crate: `Pcm`, `SongInfo`, `DecodeJob`, `Peaks`, `PeakPyramid`, `GapLen`, `ChannelMode`, the EQ presets, and crossbeam's `Receiver`.
- Times are seconds of the original song; speed is a ratio in `SetSpeed`, a `Speed` in `Params`.
- Out-of-range commands are clamped with `Warning(Clamped)`; commands invalid in the current state are ignored with `Warning(Rejected)`.
- `Load` keeps the old song playing until the new one has its first chunk; a failed load with a song loaded is a warning, not an error. A newer `Load` supersedes an older one.
- Without a tempo grid, gaps in beats and the count-in are off.
- Stems (M5-07, SPEC-DSP-041): `StemTracks::new(&[&[f32]], rate, channels)` (16-bit, built by the caller off the engine's threads), `Command::LoadStems(tracks)` plays their mix through the one chain instead of the song; `SetStem{stem, level}`, `SetStemMix(Vec<StemLevel>)`, `UnloadStems`. Export the same mix with `lento_render::mix_stems(tracks.pcm(), levels)` (shared buffers, one copy of the stems).
- Nested stems (M7-03, ADR 0011): `StemTracks::nested(&names) -> Result<_, EngineError>` names the stems; a `<parent>/<child>` stem nests under its loaded parent (parent silent, its level carries to the children). The rule runs on the control thread in `SetStemMix`/`SetStem` and in the export via `pcm()`; the DSP thread gets plain levels.
- The snapshot is published before each event is sent. `Playback` is called only on the control thread; the audio and DSP threads are internal.
- Depends on: dsp, decode, audio-out, analysis, types. Used by: CLI, GUI, control.

## Public API

```rust
Engine::new(EngineConfig) -> Result<(Engine, Receiver<Event>), EngineError>   // NoAudio (no sound)
Engine::live(EngineConfig, device: Option<&str>) -> Result<(Engine, Receiver<Event>), EngineError>  // cpal output (M2-07c)
Engine::with_playback(EngineConfig, impl Playback) -> Result<(Engine, Receiver<Event>), EngineError>
AudioPlayback::<O: lento_audio_out::AudioOutput>::new(output: O) -> Result<Self, EngineError>  // impl Playback
// e.g. Engine::with_playback(cfg, AudioPlayback::new(NullOutput::new(clock))?)
engine.send(Command)            // never blocks; ignored after shutdown
engine.snapshot() -> PlayerSnapshot   // lock-free (seqlock): state, loading, params, position, duration, song
                                      // retries without bound while a write is in progress: not for RT threads
engine.try_snapshot() -> Option<PlayerSnapshot>   // bounded retries; None if every try overlapped a write
engine.song_pcm() -> Option<Pcm>   // current song's audio (read-only, grows while decoding); set before
                                   // `Loaded`, None after `Unload`; short lock: not for RT threads (M3-05)
EngineConfig { params: Params }       // #[non_exhaustive]; EngineConfig::with_params(p)
Params { speed: Speed, pitch: Pitch, volume_db: f32 /* -inf..=+12 */, quality: Quality, bypass: bool,
         eq: EqSettings, channel_mode: ChannelMode, balance: f32 /* ±100 */, mono: bool, limiter: bool /* default on */,
         rewind_on_stop: f64 /* 0–99 s, 0 off */, start_delay: f64 /* 0–30 s */, formant: bool /* off; the session default (on) is sent by control */ }
         // build with `..Params::default()` (fields get added; not #[non_exhaustive] so that works)
EqSettings { bands: [f32; EQ_BANDS] /* ±12, 0.5 dB */, preamp_db: f32 /* -12..=6 */, bypass: bool }  // Default flat; from_preset(&EqPreset)
// Re-exported from dsp (front ends never depend on dsp): ChannelMode {Stereo, Left, Right, Mono, Swap, Invert},
// EQ_BANDS (10), EQ_BAND_HZ, EqPreset, EQ_PRESETS (6), eq_preset(key), MAX_VOLUME_DB (12), CLIP_INDICATOR_DB (6)
PlayerSnapshot { .., limiter_gr_db: f32 }   // peak-held, falls 20 dB/s; snapshot.clipping() = > 6 dB (SPEC-DSP-030 AC4)
```

`probe(path: &Path) -> Result<SongInfo, DecodeError>`: opens the file, reads its properties,
decodes nothing. `start_decode(path) -> Result<(SongInfo, DecodeJob), DecodeError>`: opens the file and spawns a background decode (offline front ends; `DecodeJob::{pcm, cancel, is_finished, join}`).
Re-exported: `Peaks` and `PeakPyramid` (from analysis, waveform data for front ends), `GapLen` (from dsp:
`Seconds(f64)` of output time or `Beats(f64)` of the grid). Re-exported from decode: `Pcm`, `SongInfo`, `DecodeJob`, `DecodeError`, `DecodeErrorKind` (= `ErrorKind`).

`Receiver` is `crossbeam_channel::Receiver` (unbounded), re-exported so front ends need no channel crate.

**Command:** `Load{path}`, `Unload`, `Play`, `Pause`, `Stop`, `TogglePlay`, `Seek{pos: Time}`,
`Nudge{delta: f64}`, `SetSpeed(f64 ratio)`, `SetPitch{semitones, cents}`, `SetVolume(f32 dB)`,
`SetQuality(Quality)`, `SetBypass(bool)`, effects (M4-08): `SetEq{band, db}` (band ≥ 10 rejected),
`SetEqBands{bands, preamp_db}` (a preset, session or loop recall in one command), `SetEqPreamp(f32)`,
`SetEqBypass(bool)`, `SetChannelMode(ChannelMode)`, `SetBalance(f32)`, `SetMonoProcessing(bool)`,
`SetLimiter(bool)`, extras (M4-13a): `SetRewindOnStop(f64)` (Stop goes back s from where it stopped, clamped
at 0, instead of to the last start; `SPEC-PLAY-010` AC3), `SetStartDelay(f64)` (silence before every play from stopped/paused;
a seek or pause cancels it; `SPEC-LOOP-013` AC1), `SetFormant(bool)` (M4-13b, `SPEC-PLAY-030` AC6: the DSP step sets it on the chain's audible
engine every step and on each swapped-in spare; an engine without the option ignores it),
`SetLoopCount(Option<u32>)` (1–999 passes then
pause exactly at B, `None` forever; in `LoopSettings::count`, echoed by `LoopChanged`; AC2) (dB values clamped and rounded to 0.5 dB, warning only when out of range or NaN → 0), `SetLoop(Option<LoopRegion>)` (Some turns looping on,
None clears A/B), `SetLoopRegion(LoopRegion)` (moves A/B, looping unchanged; M7-13c), `SetLooping(bool)`, `SetLoopCrossfade(f64 ms, clamped 5–20)`,
`SetTempoGrid(Option<TempoGrid>)`, `SetPreRoll{secs: f64 (0–10), every_pass}`,
`SetGap(Option<GapLen>)` (seconds 0–10, beats 0–256), `SetCountIn{beats: u8 (0–8, 0 = off),
every_pass}`, `PlayFromA` (needs a region; turns looping on; starts at A − pre-roll, clamped to
0, and counts in), `PlayFromLastStart` (`SPEC-PLAY-011` AC3),
`StartTrainer(TrainerSettings)` (needs a region, like `PlayFromA`), `StopTrainer`,
`PlayCue{samples: Arc<[f32]>, rate: u32}` (M4-17c, the trainer chime: a mono sound ≤ 2 s mixed once
over the music like the count-in clicks, volume and limiter apply; ignored unless `Playing`, silently;
a new cue restarts it; a pause, seek or new song cuts one already playing; never exported),
`LoadStems(StemTracks)`, `UnloadStems`, `SetStem{stem: usize, level: StemLevel}`, `SetStemMix(Vec<StemLevel>)` (see Stems below), `Shutdown`.
Loop commands work in every state and echo `LoopChanged(LoopSettings{region, enabled,
crossfade_ms, grid, pre_roll, pre_roll_every_pass, gap, count_in, count_in_every_pass})`
(`#[non_exhaustive]`). `SetLoop` is rejected with no song and none loading; it is clamped to
the song (`Warning(Clamped)`); `None` also turns looping off. Pre-roll, gap and count-in out
of range (or NaN: 0) are clamped with `Warning(Clamped)` first. `Load` clears region and grid
at once (they belong to the song; a failed load clears them too); crossfade, pre-roll, gap and
count-in are practice settings and are kept. Loop commands sent while it loads are kept for
the new song (fitted when it is ready). Beat length = the grid's 60/BPM: **without a grid,
gaps in beats and the count-in are off** ("beats per loop" is not wired yet).

**Event:** `StateChanged(PlayState)`, `LoadStarted{path}`, `Loaded{info: SongInfo}`,
`LoadProgress{frames, fraction: Option<f32>}`, `Decoded{duration}`, `Position{pos}`,
`ParamsChanged(Params)`, `LoopChanged(LoopSettings)`, `LoopWrapped{pass}`,
`Trainer(TrainerProgress)`, `SongEnded` (once, when the song end pauses playback; not for
a loop-count stop: the front end's playlist hook, `SPEC-PLAY-010` AC4), `Xrun{count}`, `DeviceChanged`, `DeviceLost`,
`Warning(EngineWarning::{Rejected{command, state}, Clamped(RangeWarning), LoadFailed(EngineError),
Truncated{at: Time, error}})`,
`Error(EngineError::{Decode(Arc<DecodeError>), Output(String), Thread(&str), Stems(&str)})`.

**Playback** (the seam, called only on the control thread): `attach(Pcm)` (on error the old
song must stay attached and unchanged), `detach()`, `play()`,
`pause()`, `seek(Time)`, `set_params(&Params)`, `position() -> Time`,
`poll_event() -> Option<PlaybackEvent::{Xrun, DeviceChanged, DeviceLost, EndOfSong, LoopDone, LoopWrapped{count}, TrainerStopped{speed}}>`
(`LoopDone`: the loop count's last pass reached B; the engine pauses like `EndOfSong` but sends no `SongEnded`),
`set_loop(&LoopSettings)` (provided, default ignores it; the region loops only while
`enabled`; `LoopWrapped` = wraps heard since the last report), `seek_loop_start(Time)`
(provided, default `seek`: the playhead to A − pre-roll, plus the count-in),
`wants_poll() -> bool` (provided, default `false`: while true the control thread polls every
10 ms even with no song, so device events are not late),
`set_trainer(Option<TrainerSettings>)` (provided, default ignores it: the speed then steps
by `set_params` as wraps are heard; applies from the next seek on); `cancel_trainer()` (provided: stop for an explicit speed that follows; a bare `set_trainer(None)` keeps a step already rendered and reports `TrainerStopped`, this drops it);
`take_gain_reduction_db() -> f32` (provided, default 0: the limiter's peak since the last call; the control thread polls it every tick for the snapshot meter);
`set_stems(Option<&StemTracks>)` and `set_stem_mix(&[StemLevel])` (provided, default ignore them; `attach`/`detach` drop the stems).

**Stems** (M5-07, `SPEC-DSP-041`): `StemTracks::new(stems: &[&[f32]], sample_rate, channels) -> Result<_, EngineError::Stems>`
(one interleaved slice per stem, e.g. `lento_stems::Stems` in order; converts to a shared 16-bit `dsp::StemPcm` and builds a `StemMix` over it, allocates: call it
off the engine's threads; the f32 stems can be dropped then), `len()`, `pcm() -> &StemPcm` (M5-16: the buffers the engine plays, for `lento_render::mix_stems`; valid after a load). Clone shares the one mix: the first accepted `LoadStems` takes it (a later one with a
clone is rejected). `StemLevel{gain_db, mute, solo}` (`lento_types`, re-exported; `Default` neutral). `LoadStems` is
rejected without a song, while one loads, or for another rate or channel count; it plays the stems from the playhead
(a new chain, like a seek: a short fade) with a neutral mix. `SetStem` (stem index < count) and `SetStemMix` (missing
levels neutral, extra ignored) are rejected without stems; gains above +6 dB are clamped (`Clamped "stem gain"`),
NaN keeps the old level (warned). `UnloadStems` plays the song again; `Load`/`Unload` drop the stems. No event echoes
the mix (the front end keeps it, e.g. in the session). Any stem count ≥ 1.

**Trainer** (`SPEC-TRAIN-001`): `TrainerSettings{start: Speed, target: Speed, step: f64
points (0.1–50), every: u32 passes (1–99)}` (`#[non_exhaustive]`, `::new(..)`, `Default` 60 →
100, 5, 2; out-of-range step/every are clamped when used), `speed_after(passes) -> Speed`.
`TrainerProgress{settings, running, speed, passes, pass_in_step (1..=every), progress
(0..=1)}` (`#[non_exhaustive]`).

## State machine

| From \ command | Play | Pause | Stop | TogglePlay | Seek/Nudge | Unload |
|---|---|---|---|---|---|---|
| Empty | ✗ | ✗ | ✗ | ✗ | ✗ | ✗ |
| Loading | ✗ | ✗ | ✗ | ✗ | ✗ | → Empty |
| Ready | → Playing | ✗ | ✗ | → Playing | Position | → Empty |
| Playing | ✗ | → Paused | → Ready at last start | → Paused | Position | → Empty |
| Paused | → Playing | ✗ | → Ready at last start | → Playing | Position | → Empty |
| Error | ✗ | ✗ | ✗ | ✗ | ✗ | → Empty |

✗ = ignored with `Warning(Rejected)`. Parameter commands: every state, then `ParamsChanged`
(after `Warning(Clamped)` if clamped). `Load`: every state, see below.

## Invariants

- **Load:** `LoadStarted`, then `StateChanged(Loading)` only if no song is loaded. The current
  song keeps playing until the new file is open **and** its first chunk (65,536 frames) is
  decoded; then `Loaded`, `Position 0`, `StateChanged(Ready)` (sent even Ready → Ready: new
  song, stopped). `LoadProgress`/`Decoded` continue while decoding goes on in the background.
- A newer `Load` (or `Unload`) supersedes a load still opening or still decoding its first
  chunk; its result is dropped silently.
- `LoadProgress` is tagged with the load that opened the song being decoded, so a later
  `Load` (even one that fails) does not hide the current song's progress.
- **Error only when nothing playable is loaded.** A failed load (open, first chunk, or
  `attach`) with a song loaded sends `Warning(LoadFailed)` and that song keeps its state and
  playhead (`SPEC-PLAY-001` AC4); with no song it sends `Error` and goes to `Error`. A decode
  that fails after the switch sends `Warning(Truncated{at})`; the decoded part stays playable
  and `duration` becomes `at`. (Symphonia rarely fails mid-file: cut or damaged files usually
  just decode shorter.)
- `LoopWrapped{pass}` is sent as each wrap is heard; `pass` counts wraps since the loop started
  (set or turned on from off, a seek, `PlayFromA`): the first is 1. A nudge (`SetLoop` on an
  active loop) and pause/resume keep counting (`SPEC-LOOP-002` AC5).
- **Trainer:** `StartTrainer` sends `ParamsChanged` (start speed), `Trainer{running}`, then
  does `PlayFromA`. Its passes count wraps heard since the start (seeks do not reset them);
  after each, `ParamsChanged` if the speed stepped, then `Trainer`. `StopTrainer`, `SetSpeed`
  (AC7), `Load` and `Unload` stop it with `Trainer{running: false}`, keeping the speed.
  A step already rendered but not yet heard is kept (no jump back mid-pass): the audio side
  reports `PlaybackEvent::TrainerStopped{speed}` (only while no new speed was set), and the
  engine adopts it with `ParamsChanged`. A seek during a run starts the new chain at
  `speed_after(passes heard)`.
  While it runs, the audio side owns the speed: `set_params` speeds are ignored by the DSP.
- Seek clamps to `[0, duration]` (`SPEC-PLAY-011` AC4); with the length unknown only the start
  clamps, never to what is decoded (the cursor waits for the decoder). `Stop` returns to where the last
  `Play` began (`SPEC-PLAY-010` AC2). `EndOfSong` while playing → `Paused`.
- `DeviceLost` while playing → `Paused` + one `DeviceLost`; repeats are ignored until the next
  successful `Play`.
- The snapshot is published before each event is sent, so after an event the snapshot is at
  least that new; a state change also refreshes the position (the song end reads the end). Position is refreshed every 10 ms while a song is loaded; `Event::Position`
  is also sent every 30 ms while playing and the playhead moves (`SPEC-PLAY-012`).
- Replaced songs are dropped (decode cancelled and joined) on a reaper thread, never on the
  control thread. Shutdown (`Command::Shutdown` or dropping the last `Engine`) joins the
  control thread and waits at most 1 s for `open()` threads and stuck decoders; the event
  stream then disconnects.

## `AudioPlayback` (live audio)

- Threads: control (calls `Playback`), `engine-dsp` (renders the `dsp::Chain` ~50 ms ahead
  into an `rtrb` ring, 512-frame blocks plus a `Mark{generation, src, step, end}` per block),
  the output callback (only copies, fades ≤ 5 ms, publishes the playhead), and
  `engine-audio-worker` (builds + warms stretchers, drops everything replaced).
- `rt-critical`: `Dsp::step`, `Render::render`, `write_ring`, `CursorSource::{read, seek}`,
  `LoopSource` (all, incl. `set_pre_roll`, `seek_loop_start`, `take_seam`), `Stepped` (all),
  `rt::{train, apply_loop, start_loop}`,
  `StampCell::store`, `History::{push, stamp_at}` (in `src/audio/`). No-alloc test:
  `audio::rt_tests::dsp_step_and_callback_do_not_allocate` (play, seek, swap, speed/pitch/
  volume/bypass, pause, song end). The DSP thread's only syscall is its idle `park_timeout`
  (2 ms), outside the step; the callback never wakes it.
- Effects (M4-08): `Shared::set_params` stores EQ, matrix and limiter settings in atomics behind a
  seqlock (`seq` odd while storing; a torn load is skipped and retried next step); the DSP step applies only what changed (an unchanged EQ is not
  retargeted, so flat stays bit-exact). A seek's new chain gets them in `rt::live` before its
  first frame (the matrix snaps; its EQ starts with clean filter state, which is what
  `Chain::reset_effects` is for inside one chain — never needed here). The DSP step adds the
  chain's `gain_reduction_db` to `Shared::gr` (`fetch_max` on the bits).
- One-channel engine (`SPEC-PLAY-052` AC3): while the matrix sends one signal to both ears
  (left/right/mono/balance ±100/mono processing) of a ≥ 2-channel song, the control thread keeps
  `SPARES` one-channel spares as well (key `channels: 1`). A seek installs one in the new chain
  before its first frame (the full-channel instance `Chain::new` needs is retired at once: two
  spares per seek in those modes). A seek waits for a one-channel spare that is still being built
  (after `attach` the full-channel one is ready first; without the wait the first chain swapped
  it in while playing and differed from the render, -47 dBFS, SPEC-EXP-001). While playing, the DSP step publishes
  `stretch_channels_pending()` with its count of messages received (`Shared::wanted`); the
  control thread swaps a spare of that channel count in only when that count equals the
  messages it sent, so it never answers a stale request twice. A quality swap uses the
  one-channel key when the matrix wants it.
- Start delay: `play()` (from not playing) stores `start_delay × rate` frames in `Shared::delay`;
  the callback (`Render::wait`, rt-critical, CAS) plays that much silence before the ring once
  the old audio has faded (gain 0), with the playhead held. `pause` and every seek store 0: a
  seek cancels the delay. Known limit: a Play that comes while a pause is still fading out
  (≤ 5 ms) skips the delay.
- Loop count: `LoopSource::set_count` (via `apply_loop`). Passes count per chain from the loop
  start; every seek restarts the count (as the control side's passes). Raising the count (or
  `None`) during the last pass loops on. When the last pass starts (and the
  playhead is before B), the reader's loop is turned off and `LoopSource::read` ends at B; the DSP
  step cuts the stretcher tail there (as at the song end) and publishes B in `Shared::end_at` /
  `end_gen`, so `position()` reports exactly B and `poll_event` returns `LoopDone`. Play after
  that goes on past B.
- Settings: atomics, read by the DSP thread every step. Quality: a spare for the new key is
  built on the worker and sent as `ToDsp::Swap` (the chain primes it and crossfades; old
  stretcher retired ≈ 170 ms of output later at 48 kHz, frame-counted). `set_params` itself
  takes ≈ 0.04 ms.
- Seek: a new chain from a spare warmed stretcher (2 kept), built on the control thread
  (`Chain::new` allocates ≈ 1 MB, no warm-up), new generation; the callback fades out older
  generations and drops them; pause and seek mark the ring stale at once, so while a seek
  waits (coalesced) for a spare the output is silent and the position is the target. An
  underrun fades the last frame out over 5 ms and is reported as `Xrun`. The callback plays only the blocks queued
  when it starts, so its output depends on the ring, not on thread timing. The DSP thread
  keeps ≥ 50 ms and ≥ 2 periods queued (the granted period, or the largest callback of the last
  0.5–1 s if larger: it decays, `SPEC-PLAY-020` AC3;
  ring sized for periods up to `MAX_PERIOD` = 8192 frames), and after a seek queues that
  much of the new chain behind the stale audio, so the switch happens in the same callback;
  a new chain too short to fill the callback waits for the next one.
  Fade-ins (play, resume, seek) start at the first frame of sound: the chain's 4 ms
  look-ahead silence (a hold mark) is not faded over. Pause = stop the
  callback consuming + seek to the heard position, so play resumes exactly there.
- Loops: the chain's source is `LoopSource` (`looping.rs`): the dsp `LoopReader` plus 64
  anchors `(frames read, song frame, wraps)`, one per jump, mapping `source_position()` back to
  song frames (crossfade frames count toward B). A block is split at a jump (≤ 3 `Mark`s); the
  stamp carries the wraps heard, reported per generation as `LoopWrapped`. Each new chain gets
  the loop after its seek: a seek before B loops, one past B plays on.
- Stems (M5-07): the reader's input is `looping::Input::{Song(CursorSource), Stems(StemMix), Carry}`. The session
  holds `StemState::{Off, Parked(StemMix), Live}`: `set_stems` parks the mix and restarts at the heard position;
  `send_chain` puts a parked mix into the new chain, else (stems live) builds it with `Carry`, and the DSP thread
  moves the mix over from the chain it replaces (`LoopSource::adopt`, a swap plus a seek of the mix alone to the reader's
  position before the first read): one mix, never copied, its glides continue; the old chain keeps `Carry` and goes to the trash, so the mix's `Arc` stem buffers never drop on the DSP thread. A failed send parks the mix again.
  Levels: `set_stem_mix` stores the wanted levels; `service` applies them to a parked mix directly, or pushes
  `ToDsp::Stem(i, level)` for each changed stem (`rt-critical`, glides; retried when the queue is full).
- Cue (M4-17c): `Playback::play_cue` (default no-op) converts the samples to the output rate on
  the control thread (linear, ≤ 2 s, `Box<[f32]>`) and pushes `ToDsp::Cue`; the DSP thread hands it
  to `Chain::play_cue` and sends a replaced buffer back as `Trash::Cue` (no chain: the cue itself).
  A cue sent while a seek waits for its stretcher is kept on the session and installed on the new
  chain in `send_chain` (the trainer's "ramp again" seeks with the chime); `pause` drops it. A
  chain replaced (seek, pause) takes its cue to the trash with it.
- Pre-roll, gap, count-in (M2-07a2): `rt::apply_loop` hands every setting to each new chain
  and through `ToDsp::Loop(LoopSettings)` to the playing one (from the next wrap, as in dsp).
  A `seek_loop_start` marks the pending seek; its chain calls `seek_loop_start` on the reader
  and `start_count_in` (`rt::start_loop`); a pause within 0.5 ms of that target keeps the mark
  (play counts in again); a plain seek, or a pause anywhere else, drops it (resume plays no
  count-in). Known limit: with count-in every pass but not pre-roll every pass, a pause in a
  later gap resumes without the count-in. `LoopSource` forwards `take_seam` and anchors wraps at A − pre-roll with
  "every pass". During a gap rest the source position holds: marks carry `rest` (step 0, not
  starved), which the callback fades in like sound (unlike the start-up hold), and a block's
  first `latency_frames` are marked with the previous block's step, so the position holds and
  goes on without a jump. `Stepped` forwards `onset_bias` (the count-in placement, M2-05b3).
  Tested on the click track: pre-roll first/every pass, gap 0.3 s and 2 beats at 100/150 %
  (±2 ms), count-in R3 finer 50/100/150 % (±2 ms) and R3 short 50 % (±3 ms), trainer steps
  with a gap, no allocation.
- Position: the callback stamps `{source_frame, step, run, callback_ns, playback_ns,
  generation, ended}` for the frame one output latency back (seqlock); the control thread
  extrapolates to `stream.now_ns()`, at most `run` frames. Until the newest generation is
  heard it reports the seek target. Tested within 1 ms on `NullOutput` + `ManualClock`.
- `Engine::live` = `AudioPlayback` on `CpalOutput::default()` after
  `AudioOutput::select_device(device)`: it only checks that a default device (or one with
  that id/description, e.g. `alsa:default`) exists now, otherwise it returns
  `EngineError::Output("no audio output device available" | "no audio output device named
  \"x\"; available: …" | "… is ambiguous; use one of: …")`. Exact match: an id first,
  else a description, unique on the first host (PipeWire, PulseAudio, ALSA) that has
  it. No silent fallback from a
  named device to the default. Tested on `NullOutput` (its
  `devices` list), never a real card (`live_tests`).
- The stream opens on `attach` at the song's rate, 2 channels (mono duplicated, > 2 channels:
  first two), and runs silent while not playing. A device at another rate fails `attach`
  (no resampling yet). `DeviceLost` is passed on every time; `play` restarts the stream.

## Gotchas

- Live-audio tests on `ManualClock` must let the DSP thread fill the ring before moving the
  clock (`audio::tests::settle`; `Shared::underruns` counts dry rings), or the output depends
  on scheduling. The capture tests (`render_vs_live`, `transitions_audio`) are unit tests in
  `src/audio/` for that reason.

- With `NoAudio`, the playhead only moves on seek, so no playing position stream is sent.
- `AudioPlayback` needs a spare warmed stretcher before the first sound: a few tens of ms in
  release, ≈ 0.4 s in debug builds. Play before that is silent and the playhead holds at 0.
- No manual output offset (`SPEC-PLAY-012` AC2) and no drag-time `fast` mode (`SPEC-PLAY-040`
  AC2) yet.
- Events are not throttled: decode progress is about one event per 65,536 frames.
- A loop change applies at the reader, ≈ 0.15–0.25 s ahead of the listener at 100%: a B
  moved ahead within that wraps at the old place this pass, and after B is moved behind the
  playhead up to ≈ 0.25 s past the new B can be heard before the wrap (`SPEC-LOOP-003` AC4).
  Wraps of a chain older than the latest seek are not reported.
  Gap seconds are output time; a block that runs into a gap rest averages its step, so
  the position eases into the hold over ≤ one block (no jump). Render export of these
  settings: `render::LoopExport` (docs/api/render.md).
- Trainer steps (`stepped.rs`): the chain's engine is a `Stepped` RubberBand that splits one
  `process` block at a scheduled input frame and sets the speed there; the chain is told
  (`set_speed`, a no-op on the engine) after that `process`. A step at read frame W goes at
  input W + 2 × pad: the chain feeds from −pad, and R3 applies a ratio from the next frame
  it analyses, whose centre is one pad (half a window) behind the newest input. So it is
  heard from A on, at a fixed input frame (block-independent), no reset. Each chain
  carries a `Run{base passes heard, wraps applied}`; it is live while `Shared::trainer`
  holds its id. At 100 % (neutral settings, bypass off) the dry lane plays and the engine
  follows at 1.0×: the chain is asked for the new speed 2 × pad ahead of the wrap, so its
  dry → engine crossfade is over at the wrap, the split is scheduled once it has left dry,
  and `Stepped::set_speed` holds the scheduled speed back for its split. `Live::early`
  keeps the speed before that request while the split is unfired: a stop, a loop clear or
  a dropped schedule in that window puts the chain back to it, and the stop reports it
  (no step that was never rendered is kept). Fallbacks, not exact: bypass and a chain
  still dry at the wrap (set once the chain's playhead reaches it), and an engine swapped
  in mid-chain (quality change; set when the wrap is read, about one pad early). The input frame uses the start pad the chain began with
  (R3: 2048 at 0 and +5 st; its start delay varies with pitch, on the output side). The
  chain's position clock learns the step ≤ one `process` call late (display only).
  Measured (`rt_tests::trainer_steps_*`, click-track peaks, M2-07b3): wrap intervals
  100 → 130 % +0.3 ms, 120 → 100 % −1.1, 150 → 120 % −0.4, 200 → 180 → 160 → 150 % ≤ 0.9,
  50 → 65 % +5 st +0.5 (the old 1.5 × pad split gave +13.7, +2.7, +3.2, ≤ 1.2 and −7.2 ms).
  `SPEC-LOOP-031` AC4's fixed ±2 ms is asserted for steps within 100–150 %. The relative
  rule (in-pass jitter + 2 ms) stays elsewhere: above 150 % R3 scatters click peaks up to
  ±2 ms inside a pass; below 100 % it places them a speed-dependent distance from the
  ideal (≈ −270 frames at 50 %, −140 at 65 %, −64 at 75 %, 0 at 100–150 %, 48 kHz), so a
  step shows that difference once (15-point step 50 → 65 %: +3.2 ms, of which ≈ 2.7 is
  placement; 5-point steps < 1 ms). Not compensated: it would mean modelling R3's
  transient detection. The onset detector in `testkit` fires at the start of R3's
  transient smear (up to 16 ms before the peak at 50 %, ±3 ms from click to click): the
  earlier "half a pad" calibration was fitted to that scatter.
- No sessions or markers in the engine (`apply_session` from the t3-a2 sketch is left out);
  `session::Recalled` pitch/cents/eq (loop owns settings) are applied by `control` with
  `SetPitch`/`SetEqBands`.
- A new chain (every seek and pause) starts at its volume and EQ: the chain snaps them (and
  the matrix) until its first frame (M4-08 review).
