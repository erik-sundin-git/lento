# `slowdown-engine` context pack

The player engine. Front ends send `Command`s and read `Event`s; a control thread owns the
state machine. M1-09a: control only, no audio. M1-09b plugs audio in behind `Playback`.

## Public API

```rust
Engine::new(EngineConfig) -> Result<(Engine, Receiver<Event>), EngineError>   // NoAudio for now
Engine::with_playback(EngineConfig, impl Playback) -> Result<(Engine, Receiver<Event>), EngineError>
engine.send(Command)            // never blocks; ignored after shutdown
engine.snapshot() -> PlayerSnapshot   // lock-free (seqlock): state, loading, params, position, duration, song
                                      // retries without bound while a write is in progress: not for RT threads
engine.try_snapshot() -> Option<PlayerSnapshot>   // bounded retries; None if every try overlapped a write
EngineConfig { params: Params }       // #[non_exhaustive]; EngineConfig::with_params(p)
Params { speed: Speed, pitch: Pitch, volume_db: f32 /* -inf..=0 */, quality: Quality, bypass: bool }
```

`probe(path: &Path) -> Result<SongInfo, DecodeError>`: opens the file, reads its properties,
decodes nothing. `start_decode(path) -> Result<(SongInfo, DecodeJob), DecodeError>`: opens the file and spawns a background decode (offline front ends; `DecodeJob::{pcm, cancel, is_finished, join}`).
Re-exported from decode: `SongInfo`, `DecodeJob`, `DecodeError`, `DecodeErrorKind` (= `ErrorKind`).

`Receiver` is `crossbeam_channel::Receiver` (unbounded).

**Command:** `Load{path}`, `Unload`, `Play`, `Pause`, `Stop`, `TogglePlay`, `Seek{pos: Time}`,
`Nudge{delta: f64}`, `SetSpeed(f64 ratio)`, `SetPitch{semitones, cents}`, `SetVolume(f32 dB)`,
`SetQuality(Quality)`, `SetBypass(bool)`, `Shutdown`.

**Event:** `StateChanged(PlayState)`, `LoadStarted{path}`, `Loaded{info: SongInfo}`,
`LoadProgress{frames, fraction: Option<f32>}`, `Decoded{duration}`, `Position{pos}`,
`ParamsChanged(Params)`, `Xrun{count}`, `DeviceChanged`, `DeviceLost`,
`Warning(EngineWarning::{Rejected{command, state}, Clamped(RangeWarning), LoadFailed(EngineError),
Truncated{at: Time, error}})`,
`Error(EngineError::{Decode(Arc<DecodeError>), Output(String), Thread(&str)})`.

**Playback** (the seam, called only on the control thread): `attach(Pcm)` (on error the old
song must stay attached and unchanged), `detach()`, `play()`,
`pause()`, `seek(Time)`, `set_params(&Params)`, `position() -> Time`,
`poll_event() -> Option<PlaybackEvent::{Xrun, DeviceChanged, DeviceLost, EndOfSong}>`.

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
- Seek clamps to `[0, duration]` (`SPEC-PLAY-011` AC4). `Stop` returns to where the last
  `Play` began (`SPEC-PLAY-010` AC2). `EndOfSong` while playing → `Paused`.
- `DeviceLost` while playing → `Paused` + one `DeviceLost`; repeats are ignored until the next
  successful `Play`.
- The snapshot is published before each event is sent, so after an event the snapshot is at
  least that new. Position is refreshed every 10 ms while a song is loaded.
- Shutdown (`Command::Shutdown` or dropping the last `Engine`) joins the control and decode
  threads; the event stream then disconnects. A hung `open()` is waited for at most 1 s.

## Gotchas

- `Event::Position` is sent on seek/nudge/stop/load only; the ~30 Hz playing stream is M1-09b.
- Events are not throttled: decode progress is about one event per 65,536 frames.
- No sessions, loops, markers or EQ yet (`apply_session` from the t3-a2 sketch is left out).
