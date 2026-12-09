// SPDX-License-Identifier: GPL-3.0-or-later
//! The decoded song in RAM: interleaved f32 in fixed-size chunks, readable while it grows.

use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Frames per chunk: 1.36 s at 48 kHz. The decoded prefix grows in steps of this size.
pub const CHUNK_FRAMES: usize = 1 << 16;
/// Chunk slots per song: 2^31 frames, over 12 hours at 48 kHz.
const MAX_CHUNKS: usize = 1 << 15;

const DECODING: u8 = 0;
const COMPLETE: u8 = 1;
const STOPPED: u8 = 2;

/// Why a decode ended before the whole song was in RAM.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopReason {
    /// A decode error (see the job's `DecodeError`).
    Error,
    /// The decode was cancelled.
    Cancelled,
    /// The decode thread panicked or never started.
    Aborted,
}

#[derive(Debug)]
struct Inner {
    sample_rate: u32,
    channels: u16,
    /// Length reported by the container, used for seeks while decoding.
    expected: Option<u64>,
    chunks: Box<[OnceLock<Box<[f32]>>]>,
    frames: AtomicU64,
    state: AtomicU8,
    reason: AtomicU8,
    /// Wakes [`Pcm::wait_ready`] when a chunk is published or decoding ends. Only the decode
    /// thread and blocking waiters touch it; the lock-free read path never does.
    progress: (Mutex<()>, Condvar),
}

impl Inner {
    fn notify(&self) {
        // Taking the lock orders the notify after a waiter's check-then-wait.
        drop(self.progress.0.lock().unwrap_or_else(|e| e.into_inner()));
        self.progress.1.notify_all();
    }
}

/// Result of [`Pcm::wait_ready`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaitStatus {
    /// The frame is decoded and readable.
    Ready,
    /// Decoding has ended (complete or stopped) and the frame is past what it left.
    End,
    /// The timeout passed while the frame was still being decoded.
    TimedOut,
}

/// Shared handle to decoded audio. Cloning is cheap. All reads are lock-free and
/// allocation-free, so the DSP thread may read the prefix while decoding continues.
#[derive(Clone, Debug)]
pub struct Pcm(Arc<Inner>);

impl Pcm {
    /// Complete audio from interleaved samples in memory (a partial last frame is dropped),
    /// e.g. a stem mix to export. `None` if longer than a decoded song may be. Allocates.
    pub fn from_interleaved(sample_rate: u32, channels: u16, samples: &[f32]) -> Option<Pcm> {
        let ch = usize::from(channels.max(1));
        let whole = samples.len() / ch * ch;
        let mut w = PcmWriter::new(sample_rate, channels, Some((whole / ch) as u64));
        w.push(&samples[..whole]).ok()?;
        w.complete().ok()
    }

    /// Sample rate in Hz.
    pub fn sample_rate(&self) -> u32 {
        self.0.sample_rate
    }

    /// Interleaved channels per frame, as in the file.
    pub fn channels(&self) -> u16 {
        self.0.channels
    }

    /// Frames decoded and readable so far. Final once [`Pcm::is_complete`] is true.
    pub fn frames_ready(&self) -> u64 {
        self.0.frames.load(Ordering::Acquire)
    }

    /// True once the whole file is decoded.
    pub fn is_complete(&self) -> bool {
        self.0.state.load(Ordering::Acquire) == COMPLETE
    }

    /// True if decoding ended early (error, cancel or a dead decode thread). The published
    /// prefix stays readable; the last, partly filled chunk is dropped.
    pub fn is_stopped(&self) -> bool {
        self.0.state.load(Ordering::Acquire) == STOPPED
    }

    /// Why decoding stopped, if it did.
    pub fn stop_reason(&self) -> Option<StopReason> {
        if !self.is_stopped() {
            return None;
        }
        Some(match self.0.reason.load(Ordering::Acquire) {
            0 => StopReason::Error,
            1 => StopReason::Cancelled,
            _ => StopReason::Aborted,
        })
    }

    /// The song length in frames: exact once decoding has ended, the container's figure while
    /// it runs, `None` if that is unknown.
    pub fn length(&self) -> Option<u64> {
        if self.0.state.load(Ordering::Acquire) == DECODING {
            self.0.expected
        } else {
            Some(self.frames_ready())
        }
    }

    /// Duration of the frames ready so far, in seconds.
    pub fn duration_secs(&self) -> f64 {
        self.frames_ready() as f64 / self.sample_rate() as f64
    }

    /// The frame for source time `secs`, rounded to the nearest frame and clamped to
    /// `0..=length()` (SPEC-PLAY-011 AC4). This is the sample-accurate seek (SPEC-PLAY-002
    /// AC2). It does not depend on how much is decoded yet.
    pub fn frame_at(&self, secs: f64) -> u64 {
        let f = (secs * self.sample_rate() as f64).round();
        if f.is_nan() || f <= 0.0 {
            return 0;
        }
        let f = f as u64;
        self.length().map_or(f, |len| f.min(len))
    }

    /// `rt-critical`. Copy interleaved frames starting at `start` into `out` (whole frames
    /// only). Returns the number of frames copied, fewer than requested at the decoded end.
    pub fn read(&self, start: u64, out: &mut [f32]) -> usize {
        let ch = self.channels() as usize;
        let end = self.frames_ready();
        let mut pos = start;
        let mut done = 0;
        let want = out.len() / ch;
        while done < want && pos < end {
            let (ci, off) = ((pos as usize) / CHUNK_FRAMES, (pos as usize) % CHUNK_FRAMES);
            let Some(chunk) = self.0.chunks.get(ci).and_then(OnceLock::get) else {
                break;
            };
            let n = (chunk.len() / ch - off)
                .min(want - done)
                .min((end - pos) as usize);
            out[done * ch..(done + n) * ch].copy_from_slice(&chunk[off * ch..(off + n) * ch]);
            done += n;
            pos += n as u64;
        }
        done
    }

    /// Block until `frame` is decoded, decoding ends, or `timeout` passes.
    ///
    /// For non-real-time consumers such as offline render (M1-07): they call this instead of
    /// retrying [`Cursor::read`] after [`ReadStatus::NotReady`], which would busy-spin a core
    /// while the decoder works. Never call it on the audio or DSP thread: it takes a lock and
    /// sleeps.
    pub fn wait_ready(&self, frame: u64, timeout: Duration) -> WaitStatus {
        // A timeout too large to represent means "wait forever".
        let deadline = Instant::now().checked_add(timeout);
        let (lock, cvar) = &self.0.progress;
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if frame < self.frames_ready() {
                return WaitStatus::Ready;
            }
            if self.0.state.load(Ordering::Acquire) != DECODING {
                // A last chunk may have been published together with the state change.
                return if frame < self.frames_ready() {
                    WaitStatus::Ready
                } else {
                    WaitStatus::End
                };
            }
            guard = match deadline {
                Some(d) => {
                    let now = Instant::now();
                    if now >= d {
                        return WaitStatus::TimedOut;
                    }
                    cvar.wait_timeout(guard, d - now)
                        .unwrap_or_else(|e| e.into_inner())
                        .0
                }
                None => cvar.wait(guard).unwrap_or_else(|e| e.into_inner()),
            };
        }
    }

    /// Copy everything decoded so far into one interleaved vector.
    pub fn to_interleaved(&self) -> Vec<f32> {
        let mut v = vec![0.0; self.frames_ready() as usize * self.channels() as usize];
        let n = self.read(0, &mut v);
        v.truncate(n * self.channels() as usize);
        v
    }
}

/// Result of [`Cursor::read`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadStatus {
    /// This many frames (at least 1) were copied, the rest of `out` is untouched.
    Frames(usize),
    /// The position is not decoded yet: `out` was filled with silence and the position did
    /// not move. Try again later. The real-time reader just plays the silence; a
    /// non-real-time caller must not retry in a loop (that busy-spins a core against the
    /// decoder) but block in [`Pcm::wait_ready`] first.
    NotReady,
    /// The position is at or past the end of the song (or of what a stopped decode left).
    End,
}

/// A playback position over a [`Pcm`].
#[derive(Clone, Debug)]
pub struct Cursor {
    pcm: Pcm,
    pos: u64,
}

impl Cursor {
    /// A cursor at frame 0.
    pub fn new(pcm: Pcm) -> Self {
        Self { pcm, pos: 0 }
    }

    /// Current frame.
    pub fn position(&self) -> u64 {
        self.pos
    }

    /// Jump to source time `secs` (see [`Pcm::frame_at`]). Works before that point is
    /// decoded: [`Cursor::read`] then reports [`ReadStatus::NotReady`] until it is.
    pub fn seek(&mut self, secs: f64) {
        self.pos = self.pcm.frame_at(secs);
    }

    /// `rt-critical`. Read the next frames into `out`. Never blocks: see
    /// [`ReadStatus::NotReady`] and [`Cursor::wait_ready`] for offline callers.
    pub fn read(&mut self, out: &mut [f32]) -> ReadStatus {
        let n = self.pcm.read(self.pos, out);
        if n > 0 {
            self.pos += n as u64;
            return ReadStatus::Frames(n);
        }
        if self.pcm.length().is_some_and(|len| self.pos >= len) {
            return ReadStatus::End;
        }
        if !self.decoding() {
            // The decoder may have published its last chunk between our read and the state
            // check: read once more before declaring the end (review round 2, N1).
            let n = self.pcm.read(self.pos, out);
            if n > 0 {
                self.pos += n as u64;
                return ReadStatus::Frames(n);
            }
            return ReadStatus::End;
        }
        out.fill(0.0);
        ReadStatus::NotReady
    }

    /// Block until the frame at the cursor is readable (see [`Pcm::wait_ready`]). Not for
    /// the real-time thread.
    pub fn wait_ready(&self, timeout: Duration) -> WaitStatus {
        self.pcm.wait_ready(self.pos, timeout)
    }

    fn decoding(&self) -> bool {
        self.pcm.0.state.load(Ordering::Acquire) == DECODING
    }
}

/// The decoder thread's side: fills chunks and publishes them. Dropping it without
/// [`PcmWriter::complete`] or [`PcmWriter::stop`] (a panic) marks the audio aborted.
#[derive(Debug)]
pub(crate) struct PcmWriter {
    pcm: Pcm,
    cur: Vec<f32>,
    next_chunk: usize,
    /// Samples held back from the end (see [`PcmWriter::hold_back`]) and the held samples.
    hold: usize,
    held: Vec<f32>,
}

/// More frames than the chunk table holds.
#[derive(Debug)]
pub(crate) struct TooLong;

impl PcmWriter {
    pub(crate) fn new(sample_rate: u32, channels: u16, expected: Option<u64>) -> Self {
        let inner = Inner {
            sample_rate,
            channels: channels.max(1),
            expected,
            chunks: (0..MAX_CHUNKS).map(|_| OnceLock::new()).collect(),
            frames: AtomicU64::new(0),
            state: AtomicU8::new(DECODING),
            reason: AtomicU8::new(0),
            progress: (Mutex::new(()), Condvar::new()),
        };
        Self {
            pcm: Pcm(Arc::new(inner)),
            cur: Vec::with_capacity(CHUNK_FRAMES * channels.max(1) as usize),
            next_chunk: 0,
            hold: 0,
            held: Vec::new(),
        }
    }

    /// Keep the last `frames` frames pushed out of the audio: they are held back and dropped
    /// at the end (container end padding whose position is only known at end of stream).
    /// The hold is capped at one second: more is a bogus value from the file, and holding it
    /// would buffer the whole stream.
    pub(crate) fn hold_back(mut self, frames: u64) -> Self {
        let frames = frames.min(u64::from(self.pcm.sample_rate()));
        self.hold = frames as usize * self.pcm.channels() as usize;
        self
    }

    pub(crate) fn pcm(&self) -> &Pcm {
        &self.pcm
    }

    /// Frames pushed so far, published or not.
    pub(crate) fn frames(&self) -> u64 {
        (self.next_chunk * CHUNK_FRAMES + self.cur.len() / self.pcm.channels() as usize) as u64
    }

    /// Append interleaved samples (whole frames).
    pub(crate) fn push(&mut self, samples: &[f32]) -> Result<(), TooLong> {
        if self.hold == 0 {
            return self.append(samples);
        }
        // Held frames count against the length limit too.
        let held = (self.held.len() + samples.len()) / self.pcm.channels() as usize;
        if self.frames().saturating_add(held as u64) > (MAX_CHUNKS * CHUNK_FRAMES) as u64 {
            return Err(TooLong);
        }
        self.held.extend_from_slice(samples);
        let over = self.held.len().saturating_sub(self.hold);
        if over > 0 {
            let held = std::mem::take(&mut self.held);
            let r = self.append(&held[..over]);
            self.held = held;
            self.held.drain(..over);
            r?;
        }
        Ok(())
    }

    fn append(&mut self, mut samples: &[f32]) -> Result<(), TooLong> {
        let cap = CHUNK_FRAMES * self.pcm.channels() as usize;
        while !samples.is_empty() {
            let n = (cap - self.cur.len()).min(samples.len());
            self.cur.extend_from_slice(&samples[..n]);
            samples = &samples[n..];
            if self.cur.len() == cap {
                self.publish()?;
            }
        }
        Ok(())
    }

    /// Append `frames` frames of silence.
    pub(crate) fn push_silence(&mut self, frames: u64) -> Result<(), TooLong> {
        const ZEROS: [f32; 1024] = [0.0; 1024];
        let mut left = frames.saturating_mul(u64::from(self.pcm.channels()));
        while left > 0 {
            let n = left.min(ZEROS.len() as u64) as usize;
            self.push(&ZEROS[..n])?;
            left -= n as u64;
        }
        Ok(())
    }

    fn publish(&mut self) -> Result<(), TooLong> {
        if self.cur.is_empty() {
            return Ok(());
        }
        let slot = self.pcm.0.chunks.get(self.next_chunk).ok_or(TooLong)?;
        let cap = self.cur.capacity();
        let full = std::mem::replace(&mut self.cur, Vec::with_capacity(cap));
        let frames = (full.len() / self.pcm.channels() as usize) as u64;
        let _ = slot.set(full.into_boxed_slice());
        self.next_chunk += 1;
        self.pcm.0.frames.fetch_add(frames, Ordering::Release);
        self.pcm.0.notify();
        Ok(())
    }

    /// Publish the tail and mark the audio complete.
    pub(crate) fn complete(mut self) -> Result<Pcm, TooLong> {
        self.publish()?;
        self.pcm.0.state.store(COMPLETE, Ordering::Release);
        self.pcm.0.notify();
        Ok(self.pcm.clone())
    }

    /// Mark the audio stopped early. The unpublished tail (less than one chunk) is dropped:
    /// the prefix that readers may already hold stays exactly as it was.
    pub(crate) fn stop(self, reason: StopReason) -> Pcm {
        self.set_stopped(reason);
        self.pcm.clone()
    }

    fn set_stopped(&self, reason: StopReason) {
        let code = match reason {
            StopReason::Error => 0,
            StopReason::Cancelled => 1,
            StopReason::Aborted => 2,
        };
        self.pcm.0.reason.store(code, Ordering::Release);
        self.pcm.0.state.store(STOPPED, Ordering::Release);
        self.pcm.0.notify();
    }
}

impl Drop for PcmWriter {
    fn drop(&mut self) {
        if self.pcm.0.state.load(Ordering::Acquire) == DECODING {
            self.set_stopped(StopReason::Aborted);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ramp(frames: usize) -> Vec<f32> {
        (0..frames * 2).map(|i| i as f32).collect()
    }

    #[test]
    fn reads_across_chunks_while_growing() {
        let mut w = PcmWriter::new(48_000, 2, None);
        let src = ramp(CHUNK_FRAMES * 2 + 100);
        w.push(&src[..(CHUNK_FRAMES + 10) * 2]).expect("push");
        let pcm = w.pcm().clone();
        assert_eq!(pcm.frames_ready(), CHUNK_FRAMES as u64);
        assert!(!pcm.is_complete());
        w.push(&src[(CHUNK_FRAMES + 10) * 2..]).expect("push");
        let pcm = w.complete().expect("complete");
        assert!(pcm.is_complete());
        assert_eq!(pcm.frames_ready(), (CHUNK_FRAMES * 2 + 100) as u64);
        assert_eq!(pcm.to_interleaved(), src);
        let mut out = vec![0.0; 20];
        let start = CHUNK_FRAMES as u64 - 3;
        assert_eq!(pcm.read(start, &mut out), 10);
        assert_eq!(out[0], (start * 2) as f32);
        assert_eq!(out[19], (start * 2 + 19) as f32);
    }

    /// SPEC-PLAY-002 AC2: a seek lands on the exact frame, clamped to the song.
    #[test]
    fn seek_is_sample_accurate_and_clamped() {
        let mut w = PcmWriter::new(48_000, 2, Some(480_000));
        w.push(&ramp(480_000)).expect("push");
        let mut c = Cursor::new(w.complete().expect("complete"));
        c.seek(5.0);
        assert_eq!(c.position(), 240_000);
        let mut out = [0.0; 4];
        assert_eq!(c.read(&mut out), ReadStatus::Frames(2));
        assert_eq!(out[0], 480_000.0);
        assert_eq!(c.position(), 240_002);
        c.seek(-1.0);
        assert_eq!(c.position(), 0);
        c.seek(99.0);
        assert_eq!(c.position(), 480_000);
        assert_eq!(c.read(&mut out), ReadStatus::End);
    }

    /// Review #4: a seek past the decoded prefix keeps its target; the cursor reports
    /// "not ready" with silence, then plays from exactly there.
    #[test]
    fn seek_beyond_decoded_prefix_waits_at_the_target() {
        let rate = 1_000; // small rate keeps 4 minutes small
        let mut w = PcmWriter::new(rate, 2, Some(240_000));
        let src = ramp(240_000);
        w.push(&src[..2 * 60_000 + 2 * CHUNK_FRAMES]).expect("push"); // > 1:00 decoded
        let mut c = Cursor::new(w.pcm().clone());
        c.seek(180.0);
        assert_eq!(c.position(), 180_000);
        let mut out = [1.0; 8];
        assert_eq!(c.read(&mut out), ReadStatus::NotReady);
        assert_eq!((out, c.position()), ([0.0; 8], 180_000));
        w.push(&src[2 * 60_000 + 2 * CHUNK_FRAMES..]).expect("push");
        w.complete().expect("complete");
        assert_eq!(c.position(), 180_000);
        assert_eq!(c.read(&mut out), ReadStatus::Frames(4));
        assert_eq!(out[0], 360_000.0, "frame 180,000 (3:00)");
    }

    #[test]
    fn hold_back_drops_the_end() {
        let mut w = PcmWriter::new(48_000, 2, None).hold_back(3);
        let src = ramp(10);
        w.push(&src[..4]).expect("push");
        w.push(&src[4..]).expect("push");
        assert_eq!(w.frames(), 7);
        assert_eq!(w.complete().expect("complete").to_interleaved(), src[..14]);
    }

    #[test]
    fn stopped_keeps_prefix_and_reason() {
        let mut w = PcmWriter::new(44_100, 1, None);
        w.push(&[1.0; 10]).expect("push");
        let pcm = w.stop(StopReason::Cancelled);
        assert!(pcm.is_stopped() && !pcm.is_complete());
        assert_eq!(pcm.stop_reason(), Some(StopReason::Cancelled));
        assert_eq!(pcm.frames_ready(), 0, "a stopped tail is not published");
        assert_eq!(Cursor::new(pcm).read(&mut [0.0; 2]), ReadStatus::End);
    }

    /// Review follow-up: an offline reader blocks instead of spinning, and wakes on publish
    /// and on the end of decoding.
    #[test]
    fn wait_ready_blocks_until_published_or_ended() {
        let mut w = PcmWriter::new(48_000, 1, None);
        let pcm = w.pcm().clone();
        let short = Duration::from_millis(20);
        assert_eq!(pcm.wait_ready(0, short), WaitStatus::TimedOut);
        let waiter = {
            let pcm = pcm.clone();
            std::thread::spawn(move || pcm.wait_ready(10, Duration::from_secs(10)))
        };
        std::thread::sleep(short);
        w.push(&ramp(CHUNK_FRAMES)[..CHUNK_FRAMES]).expect("push");
        assert_eq!(waiter.join().expect("waiter"), WaitStatus::Ready);
        let waiter = {
            let pcm = pcm.clone();
            std::thread::spawn(move || {
                pcm.wait_ready(CHUNK_FRAMES as u64 + 5, Duration::from_secs(10))
            })
        };
        std::thread::sleep(short);
        w.push(&[0.5; 3]).expect("push");
        let pcm = w.complete().expect("complete");
        assert_eq!(waiter.join().expect("waiter"), WaitStatus::End);
        assert_eq!(
            pcm.wait_ready(CHUNK_FRAMES as u64 + 2, short),
            WaitStatus::Ready
        );
        let mut c = Cursor::new(pcm);
        c.seek(99.0);
        assert_eq!(c.wait_ready(short), WaitStatus::End);
    }

    /// Review #3: a writer dropped mid-decode (panic) never leaves the audio "decoding".
    #[test]
    fn dropped_writer_marks_the_audio_aborted() {
        let w = PcmWriter::new(44_100, 1, None);
        let pcm = w.pcm().clone();
        drop(w);
        assert_eq!(pcm.stop_reason(), Some(StopReason::Aborted));
    }
}
