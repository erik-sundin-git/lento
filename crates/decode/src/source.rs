// SPDX-License-Identifier: GPL-3.0-or-later
//! Probing, metadata and the decode loop.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;

use symphonia::core::audio::{Channels, Position};
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::well_known::{FORMAT_ID_ISOMP4, FORMAT_ID_MKV};
use symphonia::core::formats::{FormatOptions, FormatReader, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{MetadataOptions, StandardTag, Tag};
use symphonia::core::units::TimeBase;

use crate::pcm::{CHUNK_FRAMES, PcmWriter, StopReason};
use crate::trim::{self, Trim};
use crate::{DecodeError, ErrorKind, MIN_DURATION_SECS, Pcm, SongInfo, mkv, mp4, support};
use symphonia::core::codecs::audio::well_known::CODEC_ID_OPUS;

/// Longest timestamp gap filled with silence; larger jumps are treated as corrupt timing.
const MAX_GAP_SECS: u64 = 2;

/// Decoding progress, reported about once per [`CHUNK_FRAMES`] and at the end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Progress {
    /// Frames decoded so far.
    pub frames: u64,
    /// Expected total, if the container reports it.
    pub total: Option<u64>,
}

impl Progress {
    /// Fraction done in `0.0..=1.0`, if the total is known.
    pub fn fraction(&self) -> Option<f64> {
        self.total
            .filter(|&t| t > 0)
            .map(|t| (self.frames as f64 / t as f64).min(1.0))
    }
}

/// A probed file, ready to decode.
pub struct Source {
    info: SongInfo,
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track_id: u32,
    time_base: Option<TimeBase>,
    trim: Trim,
    /// Ogg/Matroska Opus pre-skip (48 kHz frames), until the first packet has been checked.
    opus_pre_skip: Option<u64>,
    /// Per-file-channel `[left, right]` gains when the file has more than two channels.
    downmix: Option<Vec<[f32; 2]>>,
}

/// Gain of the centre channel into each side: -3 dB (SPEC-PLAY-001 AC6).
const CENTRE_GAIN: f32 = std::f32::consts::FRAC_1_SQRT_2;

/// Stereo downmix gains per file channel. Only front left/right and centre are kept; LFE,
/// surround and every other position are dropped (the spec names nothing else). Channels are
/// matched by position; without positions the order FL FR FC LFE BL BR is assumed.
fn downmix_gains(chs: Option<&Channels>, count: usize) -> Vec<[f32; 2]> {
    let c = CENTRE_GAIN;
    let by_index = |i: usize| match i {
        0 => [1.0, 0.0],
        1 => [0.0, 1.0],
        2 => [c, c],
        _ => [0.0, 0.0],
    };
    let Some(Channels::Positioned(set)) = chs else {
        return (0..count).map(by_index).collect();
    };
    // Buffer order is ascending position bit.
    let gains: Vec<[f32; 2]> = set
        .iter()
        .map(|p| match p {
            Position::FRONT_LEFT => [1.0, 0.0],
            Position::FRONT_RIGHT => [0.0, 1.0],
            Position::FRONT_CENTER => [c, c],
            _ => [0.0, 0.0],
        })
        .collect();
    // No front left, right or centre at all (e.g. surrounds only): never play silence;
    // fall back to the index order instead.
    if gains.iter().all(|g| *g == [0.0, 0.0]) {
        return (0..count).map(by_index).collect();
    }
    gains
}

impl std::fmt::Debug for Source {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Source")
            .field("info", &self.info)
            .finish_non_exhaustive()
    }
}

/// Probe `path`: read its format, codec and tags, and refuse what we cannot decode correctly.
pub fn open(path: &Path) -> Result<Source, DecodeError> {
    let err = |kind| DecodeError::new(path, kind);
    let file = std::fs::File::open(path).map_err(|e| err(ErrorKind::Io(e)))?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| {
            let kind = map_err(e, ErrorKind::UnknownFormat);
            err(
                if matches!(kind, ErrorKind::UnknownFormat) && is_asf(path) {
                    ErrorKind::NotYetSupported("WMA (needs the FFmpeg build feature)")
                } else {
                    kind
                },
            )
        })?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| err(ErrorKind::NoAudioTrack))?
        .clone();
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or_else(|| err(ErrorKind::NoAudioTrack))?
        .clone();
    let container = format.format_info().format;
    let decoder = support::codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default().gapless(true))
        .ok();
    let codec = decoder.as_ref().map(|d| d.codec_info().short_name);
    let mp4 = (container == FORMAT_ID_ISOMP4)
        .then(|| mp4::read(path, track.id))
        .flatten();
    let container_rate = mp4.as_ref().and_then(|m| m.media_timescale);
    support::check(&params, codec, container_rate).map_err(err)?;
    let decoder = decoder.ok_or_else(|| err(ErrorKind::UnsupportedCodec("?".into())))?;
    let mkv_padding = (container == FORMAT_ID_MKV)
        .then(|| mkv::end_padding_ns(path, track.id))
        .flatten();
    let trim = trim::plan(&track, &params, mp4.as_ref(), mkv_padding);

    let sample_rate = params
        .sample_rate
        .ok_or_else(|| err(corrupt("no sample rate")))?;
    let channels = params.channels.as_ref().map_or(0, |c| c.count()) as u16;
    let frames = trim::reported_frames(&track, &params, trim);
    let mut info = SongInfo {
        path: path.to_path_buf(),
        container: format.format_info().short_name.to_string(),
        codec: codec.unwrap_or("?").to_string(),
        sample_rate,
        channels,
        frames,
        title: None,
        artist: None,
        album: None,
    };
    read_tags(format.as_mut(), track.id, &mut info);
    if let Some(secs) = info.duration_secs().filter(|&s| s < MIN_DURATION_SECS) {
        return Err(err(ErrorKind::TooShort { secs }));
    }
    Ok(Source {
        info,
        format,
        decoder,
        track_id: track.id,
        time_base: track.time_base,
        trim,
        downmix: (channels > 2)
            .then(|| downmix_gains(params.channels.as_ref(), usize::from(channels))),
        opus_pre_skip: (params.codec == CODEC_ID_OPUS)
            .then(|| trim::opus_pre_skip(params.extra_data.as_deref()))
            .flatten(),
    })
}

fn corrupt(msg: &str) -> ErrorKind {
    ErrorKind::Corrupt(msg.to_string())
}

/// True when the file starts with the ASF header GUID (WMA/WMV): recognised only to give a
/// clear "needs FFmpeg" error (SPEC-PLAY-001 AC2).
fn is_asf(path: &Path) -> bool {
    use std::io::Read;
    const ASF_HEADER: [u8; 16] = [
        0x30, 0x26, 0xb2, 0x75, 0x8e, 0x66, 0xcf, 0x11, 0xa6, 0xd9, 0x00, 0xaa, 0x00, 0x62, 0xce,
        0x6c,
    ];
    let mut head = [0u8; 16];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut head))
        .is_ok()
        && head == ASF_HEADER
}

fn map_err(e: SymError, unsupported: ErrorKind) -> ErrorKind {
    match e {
        SymError::IoError(io) => ErrorKind::Io(io),
        SymError::Unsupported(_) => unsupported,
        other => ErrorKind::Corrupt(other.to_string()),
    }
}

/// Title, artist and album from the latest metadata revision; track tags win.
fn read_tags(format: &mut dyn FormatReader, track_id: u32, info: &mut SongInfo) {
    let mut meta = format.metadata();
    let Some(rev) = meta.skip_to_latest() else {
        return;
    };
    let track_tags = rev
        .per_track
        .iter()
        .filter(|t| t.track_id == track_id as u64)
        .flat_map(|t| t.metadata.tags.iter());
    let tags: Vec<&Tag> = rev.media.tags.iter().chain(track_tags).collect();
    for tag in tags {
        match &tag.std {
            Some(StandardTag::TrackTitle(s)) => info.title = Some(s.to_string()),
            Some(StandardTag::Artist(s)) => info.artist = Some(s.to_string()),
            Some(StandardTag::Album(s)) => info.album = Some(s.to_string()),
            _ => {}
        }
    }
}

impl Source {
    /// What we know about the song before decoding.
    pub fn info(&self) -> &SongInfo {
        &self.info
    }

    /// Decode the whole file on this thread.
    pub fn decode(self, mut progress: impl FnMut(Progress)) -> Result<Pcm, DecodeError> {
        let mut w = self.writer();
        let path = self.info.path.clone();
        let r = self.run(&mut w, &mut progress, &AtomicBool::new(false));
        finish(w, r).map_err(|k| DecodeError::new(&path, k))
    }

    /// Decode on a background thread. [`DecodeJob::pcm`] is readable at once and grows
    /// while decoding runs; `progress` is called on the decode thread. If the thread cannot
    /// start or panics, the audio is marked stopped ([`crate::StopReason::Aborted`]).
    pub fn spawn(self, mut progress: impl FnMut(Progress) + Send + 'static) -> DecodeJob {
        let mut w = self.writer();
        let pcm = w.pcm().clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let c2 = cancel.clone();
        let path = self.info.path.clone();
        let p2 = path.clone();
        let thread = std::thread::Builder::new()
            .name("decode".into())
            .spawn(move || {
                let r = self.run(&mut w, &mut progress, &c2);
                finish(w, r).map(drop).map_err(|k| DecodeError::new(&p2, k))
            })
            .ok();
        DecodeJob {
            pcm,
            cancel,
            thread,
            path,
        }
    }

    fn writer(&self) -> PcmWriter {
        // More than two channels are downmixed to stereo while decoding.
        let ch = if self.downmix.is_some() {
            2
        } else {
            self.info.channels
        };
        PcmWriter::new(self.info.sample_rate, ch, self.info.frames).hold_back(self.trim.end)
    }

    /// Frames in a packet's `dur` (valid frames, delay and padding already excluded).
    fn packet_frames(&self, dur: u64) -> u64 {
        match self.time_base {
            Some(tb) => {
                let f =
                    dur as u128 * u128::from(tb.numer.get()) * u128::from(self.info.sample_rate)
                        / u128::from(tb.denom.get());
                f as u64
            }
            None => dur,
        }
    }

    fn run(
        mut self,
        w: &mut PcmWriter,
        progress: &mut dyn FnMut(Progress),
        cancel: &AtomicBool,
    ) -> Result<(), ErrorKind> {
        let ch = self.info.channels.max(1) as usize;
        let out_ch = if self.downmix.is_some() { 2 } else { ch };
        let mut mixed: Vec<f32> = Vec::new();
        let total = self.info.frames;
        let mut report = |p: Progress| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| progress(p)))
                .map_err(|_| ErrorKind::Internal("the progress callback panicked"))
        };
        let too_long = |_| corrupt("longer than 12 hours");
        let mut buf: Vec<f32> = Vec::new();
        let (mut raw, mut next_report) = (0u64, CHUNK_FRAMES as u64);
        let (mut errors, mut decoded_ok) = (0usize, 0usize);
        let mut next_pts: Option<i64> = None;
        let coarse = self.packet_frames(1) > 1;
        loop {
            if cancel.load(Ordering::Relaxed) {
                return Err(ErrorKind::Cancelled);
            }
            let packet = match self.format.next_packet() {
                Ok(Some(p)) => p,
                Ok(None) => break,
                Err(SymError::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
                Err(e) => return Err(map_err(e, corrupt("unsupported stream feature"))),
            };
            if packet.track_id != self.track_id {
                continue;
            }
            // A packet the reader skipped (a damaged frame it resynced past) leaves a gap
            // in the timestamps: fill it with silence too (rule 4).
            // With a time base coarser than a frame (Matroska's 1 ms), each packet's
            // rounded `pts + dur` can fall one tick short of the next `pts`: that is rounding,
            // not a lost packet (which spans at least 2.5 ms, so two ticks or more).
            let (pts, dur) = (packet.pts.get(), packet.dur.get());
            let rounding = |g: i64| g == 1 && coarse;
            if let Some(gap) = next_pts
                .map(|n| pts.saturating_sub(n))
                .filter(|&g| g > 0 && !rounding(g))
            {
                // A corrupt or jumping timestamp must not produce gigabytes of zeros: a real
                // resync gap is a few frames' worth (review round 2, N2).
                let max_gap = u64::from(self.info.sample_rate) * MAX_GAP_SECS;
                let gap = self.packet_frames(gap as u64).min(max_gap);
                let (from, to) = self.trim.window(raw, gap);
                raw += gap;
                w.push_silence(to - from).map_err(too_long)?;
            }
            // A packet spans its trimmed delay and padding frames as well as `dur`.
            let span = packet.trim_start.get() + dur + packet.trim_end.get();
            next_pts = Some(pts.saturating_add(span as i64));
            let silence = self.packet_frames(dur);
            match self.decoder.decode(&packet) {
                Ok(decoded) => {
                    if decoded.spec().channels().count() != ch {
                        return Err(corrupt("channel count changed mid-stream"));
                    }
                    // The output must have the rate we promised (HE-AAC the checks in
                    // `support` missed would come out at half rate, silently wrong).
                    if decoded.spec().rate() != self.info.sample_rate {
                        return Err(if self.info.codec == "aac" {
                            ErrorKind::HeAac
                        } else {
                            corrupt("sample rate differs from the stream's")
                        });
                    }
                    buf.resize(decoded.samples_interleaved(), 0.0);
                    decoded.copy_to_slice_interleaved(&mut buf);
                    let len = (buf.len() / ch) as u64;
                    if let Some(gains) = &self.downmix {
                        mixed.clear();
                        for f in buf.chunks_exact(ch) {
                            let (mut l, mut r) = (0.0, 0.0);
                            for (x, g) in f.iter().zip(gains) {
                                l += x * g[0];
                                r += x * g[1];
                            }
                            mixed.extend([l, r]);
                        }
                    }
                    if let Some(skip) = self.opus_pre_skip.take() {
                        // The adapter drops the pre-skip from the first packet only; what
                        // does not fit in it is ours to trim (see `trim`).
                        let first = trim::opus_packet_frames(&packet.data)
                            .map_or(0, |f| f * u64::from(self.info.sample_rate) / 48_000);
                        self.trim.start +=
                            trim::opus_pre_skip_remainder(skip, self.info.sample_rate, first, len);
                    }
                    let (from, to) = self.trim.window(raw, len);
                    raw += len;
                    let src = if self.downmix.is_some() { &mixed } else { &buf };
                    w.push(&src[from as usize * out_ch..to as usize * out_ch])
                        .map_err(too_long)?;
                    decoded_ok += 1;
                }
                // A damaged packet becomes silence of its length, so later audio keeps its
                // timestamps (CLAUDE.md rule 4).
                Err(SymError::DecodeError(_)) => {
                    errors += 1;
                    let (from, to) = self.trim.window(raw, silence);
                    raw += silence;
                    w.push_silence(to - from).map_err(too_long)?;
                }
                Err(e) => return Err(map_err(e, corrupt("unsupported stream feature"))),
            }
            if w.frames() >= next_report {
                next_report += CHUNK_FRAMES as u64;
                report(Progress {
                    frames: w.frames(),
                    total,
                })?;
            }
        }
        let frames = w.frames();
        if errors > 0 && decoded_ok == 0 {
            return Err(corrupt("no packet could be decoded"));
        }
        let secs = frames as f64 / self.info.sample_rate as f64;
        if secs < MIN_DURATION_SECS {
            return Err(ErrorKind::TooShort { secs });
        }
        report(Progress {
            frames,
            total: Some(frames),
        })
    }
}

/// Mark the audio complete or stopped, according to the decode result.
fn finish(w: PcmWriter, r: Result<(), ErrorKind>) -> Result<Pcm, ErrorKind> {
    match r {
        Ok(()) => w.complete().map_err(|_| corrupt("longer than 12 hours")),
        Err(e) => {
            let reason = match e {
                ErrorKind::Cancelled => StopReason::Cancelled,
                _ => StopReason::Error,
            };
            w.stop(reason);
            Err(e)
        }
    }
}

/// A background decode. Dropping it cancels the decode (SPEC-PLAY-001 AC7).
#[derive(Debug)]
pub struct DecodeJob {
    pcm: Pcm,
    cancel: Arc<AtomicBool>,
    thread: Option<JoinHandle<Result<(), DecodeError>>>,
    path: std::path::PathBuf,
}

impl DecodeJob {
    /// The audio decoded so far; complete once the job finishes successfully.
    pub fn pcm(&self) -> &Pcm {
        &self.pcm
    }

    /// Ask the decoder to stop after the current packet.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// True once the decode thread has ended.
    pub fn is_finished(&self) -> bool {
        self.thread.as_ref().is_none_or(JoinHandle::is_finished)
    }

    /// Wait for the decode to end.
    pub fn join(mut self) -> Result<Pcm, DecodeError> {
        let err = |k| DecodeError::new(&self.path, k);
        match self.thread.take().map(JoinHandle::join) {
            Some(Ok(r)) => r.map(|()| self.pcm.clone()),
            Some(Err(_)) => Err(err(ErrorKind::Internal("the decoder panicked"))),
            None => Err(err(ErrorKind::Internal(
                "could not start the decode thread",
            ))),
        }
    }
}

impl Drop for DecodeJob {
    fn drop(&mut self) {
        self.cancel();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
