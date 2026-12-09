# lento-decode
Decodes an audio file into interleaved f32 `Pcm` in RAM, gapless (encoder delay/padding removed), optionally on a background thread while the decoded prefix is already readable. Package `lento-decode` (Symphonia). ADR 0002.

## Summary
Decodes an audio file to interleaved f32 `Pcm` in RAM, gapless (encoder delay and padding removed), optionally on a background thread while the decoded prefix is already readable (ADR 0002).
- `open(path) -> Source`; `Source::decode(progress)` (blocking) or `Source::spawn(progress) -> DecodeJob` (`pcm()`, `cancel()`, `join()`).
- `Pcm`: cheap-clone shared handle; `read(start, out)` is lock-free and `rt-critical`; `frame_at(secs)`, `duration_secs()`, `frames_ready()`, `is_complete()`.
- `Pcm::from_interleaved(rate, channels, &[f32]) -> Option<Pcm>`: complete audio from memory (M5-07: the export's stem mix).
- `Cursor::new(pcm)`: `seek(secs)`, `read(out) -> ReadStatus::{Frames(n), NotReady, End}` (`rt-critical`).
- `SongInfo` (container, codec, rate, channels, tags, `duration_secs()`); `DecodeError { path, kind: ErrorKind }`.
- Frame 0 is the first real sample, so a seek is plain indexing (`round(secs * rate)`).
- `NotReady`: `out` was filled with silence and the position did not move. Do not busy-poll: retry on the next callback.
- Offline readers use `wait_ready` (blocking, NOT rt-safe); real-time readers never call it.
- Dropping a `DecodeJob` cancels and joins the decode.
- `Pcm::channels()` is 1 or 2: more than 2 channels are downmixed to stereo at decode time (`SongInfo::channels` keeps the file's count). No resampling here.
- Refused: HE-AAC and WMA (need FFmpeg), songs under 0.25 s (`TooShort`). Loop crossfades are not done here.
- Tests: `lento_testkit::fixture(name)` returns `Option`; skip when `None`.
- Depends on: Symphonia. Used by: engine, render, control (via engine).

## Public API (crate root)
```rust
pub const MIN_DURATION_SECS: f64 = 0.25;   pub const CHUNK_FRAMES: usize = 1 << 16;
pub fn open(path: &Path) -> Result<Source, DecodeError>                       // probe; refuses what it can't decode correctly
Source::info(&self) -> &SongInfo
Source::decode(self, progress: impl FnMut(Progress)) -> Result<Pcm, DecodeError>                       // blocking
Source::spawn(self, progress: impl FnMut(Progress) + Send + 'static) -> DecodeJob                      // progress runs on decode thread
DecodeJob::{ pcm(&self) -> &Pcm, cancel(&self), is_finished(&self) -> bool, join(self) -> Result<Pcm, DecodeError> }  // Drop cancels + joins
pub struct Progress { pub frames: u64, pub total: Option<u64> }   Progress::fraction(&self) -> Option<f64>
pub struct SongInfo { path: PathBuf, container: String, codec: String, sample_rate: u32, channels: u16,
                      frames: Option<u64>, title/artist/album: Option<String> }   // all pub
SongInfo::duration_secs(&self) -> Option<f64>;  SongInfo::display_title(&self) -> String
pub struct DecodeError { pub path: PathBuf, pub kind: ErrorKind }
#[non_exhaustive] pub enum ErrorKind { Io(io::Error), UnknownFormat, NoAudioTrack, UnsupportedCodec(String),
    NotYetSupported(&'static str), HeAac, Corrupt(String), TooShort{secs: f64}, Cancelled, Internal(&'static str) }

// Pcm: cheap-clone shared handle (Arc), lock-free reads
Pcm::{ sample_rate(&self) -> u32, channels(&self) -> u16, frames_ready(&self) -> u64, is_complete(&self) -> bool,
       is_stopped(&self) -> bool, stop_reason(&self) -> Option<StopReason>, length(&self) -> Option<u64>,
       duration_secs(&self) -> f64, frame_at(&self, secs: f64) -> u64,
       read(&self, start: u64, out: &mut [f32]) -> usize,      // rt-critical; frames copied
       to_interleaved(&self) -> Vec<f32> }                     // allocates
pub enum StopReason { Error, Cancelled, Aborted }
Cursor::{ new(pcm: Pcm) -> Self, position(&self) -> u64, seek(&mut self, secs: f64), read(&mut self, out: &mut [f32]) -> ReadStatus }  // read is rt-critical
pub enum ReadStatus { Frames(usize), NotReady, End }
Pcm::wait_ready(&self, frame: u64, timeout: Duration) -> WaitStatus   // blocking; NOT rt-safe. Overflowing timeout = wait forever
Cursor::wait_ready(&self, timeout: Duration) -> WaitStatus           // waits for the cursor's position
pub enum WaitStatus { Ready, End, TimedOut }
```

## Invariants and contracts
- Frame 0 is the first real sample (encoder delay removed), so seeking is plain indexing: `frame_at(secs)` = round(secs*rate) clamped to `0..=length()`.
- Supported: WAV, AIFF, FLAC, ALAC, MP3 (LAME/Xing gapless), Ogg Vorbis. AAC, Opus, Matroska/WebM are recognised but refused (`NotYetSupported`) until M1-04b; HE-AAC -> `ErrorKind::HeAac`. Songs under 0.25 s -> `TooShort`.
- `Pcm::read` and `Cursor::read` are `rt-critical` (no alloc, no locks) and safe to call from the DSP thread while decoding continues.
- `ReadStatus::NotReady`: position not decoded yet; `out` was FILLED WITH SILENCE and the position did not move. Do NOT busy-poll it: wait (next callback / a wake-up) and retry. `End`: at/after the end (or end of what a stopped decode left). `Frames(n)` has n >= 1; rest of `out` is untouched.
- `Pcm::length()` is the container's figure (may be `None`) while decoding and exact afterwards; `seek` works before the target is decoded.
- Dropping a `DecodeJob` cancels and joins the decode. If the thread panics or can't start, the Pcm is marked stopped (`StopReason::Aborted`) and `join` returns `Internal`.
- `Pcm::read` takes whole frames only: `out.len()` should be a multiple of `channels()`.

## Gotchas
- Offline readers (render) use `wait_ready` instead of polling `NotReady`; real-time readers never call it.
- Untrusted-file safety: container trims (MP4 edit list, iTunSMPB, Matroska DiscardPadding, Opus pre-skip) are capped at 1 s each and clamped to the stream length; bogus values fall back to codec defaults silently (no warning field yet).
- Formats: WAV, AIFF, FLAC, ALAC, MP3, Vorbis, Opus (bundled libopus), AAC-LC (.m4a/.mp4/.aac), the audio track of MP4/MOV/M4V/MKV/WebM video. HE-AAC (`HeAac`) and WMA (`NotYetSupported`, detected by the ASF header) are refused with a "needs FFmpeg" message; a video with no audio gives `NoAudioTrack`. AAC in Matroska keeps +256 end frames. Raw ADTS AAC keeps unknowable end padding (+256 frames).
- Channels (SPEC-PLAY-001 AC6): mono stays mono (live output duplicates it to both ears, export keeps it mono). More than 2 channels are downmixed to stereo at decode time, matched by channel position: FL, FR, centre at -3 dB (x0.7071) into each side; LFE, surrounds and all other positions are dropped (the spec names only front + centre). Without positions, or with none of FL, FR or FC present, the index order FL FR FC LFE BL BR is assumed. So `Pcm::channels()` is 1 or 2, while `SongInfo::channels` is the file's count. The sum can exceed 1.0 (the limiter handles it). No resampling here (output rate may differ, see audio-out).
- Loop crossfades belong in the source reader before the stretcher (CLAUDE.md rule 4), not here.
- `to_interleaved` copies only what is decoded so far.
- Tests use `lento_testkit::fixture(name)` (returns `Option`; skip when `None`).

## Typical use (from `tests/decode.rs`)
```rust
let Some(path) = fixture("flac") else { return };
let pcm = open(&path)?.decode(|_| {})?;
let mut c = Cursor::new(pcm);
c.seek(5.0);
let mut buf = vec![0.0; 2 * 1000];
match c.read(&mut buf) { ReadStatus::Frames(n) => { /* use n frames */ } ReadStatus::NotReady => { /* retry later */ } ReadStatus::End => {} }
// background: let job = open(&path)?.spawn(|p| {}); job.pcm() grows; let pcm = job.join()?;
```
