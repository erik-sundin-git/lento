// SPDX-License-Identifier: GPL-3.0-or-later
//! M0 spike 2: Symphonia coverage, encoder-delay trimming and seek accuracy.
//! Run: `nix develop -c ./gen-fixtures.sh && nix develop -c cargo run --release [fixtures]`.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::units::{Time, TimeBase, Timestamp};

const FILES: &[&str] = &[
    "wav16.wav",
    "wav24.wav",
    "flac.flac",
    "aiff.aiff",
    "mp3_cbr.mp3",
    "mp3_vbr.mp3",
    "vorbis.ogg",
    "vorbis.mka",
    "opus.opus",
    "opus.webm",
    "aac_lc.m4a",
    "aac_lc_adts.aac",
    "he_aac.m4a",
    "alac.m4a",
    "video_aac.mp4",
];

const SEEK_FILES: &[&str] = &[
    "opus.opus",
    "wav16.wav",
    "flac.flac",
    "mp3_cbr.mp3",
    "mp3_vbr.mp3",
    "vorbis.ogg",
    "aac_lc.m4a",
    "alac.m4a",
    "he_aac.m4a",
    "video_aac.mp4",
];

struct Decoded {
    codec: String,
    rate: u32,
    channels: usize,
    /// Left channel only (enough for alignment checks).
    left: Vec<f32>,
    delay: Option<u32>,
    padding: Option<u32>,
    num_frames: Option<u64>,
    decode_errors: usize,
}

fn open(path: &Path) -> Result<Box<dyn FormatReader>, String> {
    let src = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mss = MediaSourceStream::new(Box::new(src), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ext);
    }
    symphonia::default::get_probe()
        .probe(
            &hint,
            mss,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|e| format!("probe: {e}"))
}

/// Symphonia's built-in codecs plus, optionally (`OPUS=1`), the libopus adapter.
fn codecs() -> &'static CodecRegistry {
    static REG: OnceLock<CodecRegistry> = OnceLock::new();
    REG.get_or_init(|| {
        let mut r = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut r);
        if std::env::var_os("OPUS").is_some() {
            r.register_audio_decoder::<symphonia_adapter_libopus::OpusDecoder>();
        }
        r
    })
}

fn ts_to_frames(ts: Timestamp, tb: Option<TimeBase>, rate: u32) -> i64 {
    match tb {
        Some(tb) => {
            (ts.get() as i128 * tb.numer.get() as i128 * rate as i128 / tb.denom.get() as i128)
                as i64
        }
        None => ts.get(),
    }
}

/// Decode (optionally after seeking to `seek_s`). For a seek, frames before the requested
/// position are discarded using packet timestamps, as the engine would.
fn decode(path: &Path, gapless: bool, seek_s: Option<f64>) -> Result<Decoded, String> {
    let mut format = open(path)?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or("no audio track")?
        .clone();
    let params = track
        .codec_params
        .as_ref()
        .and_then(|p| p.audio())
        .ok_or("no audio codec params")?
        .clone();
    let mut decoder = codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default().gapless(gapless))
        .map_err(|e| format!("decoder: {e}"))?;
    let codec = decoder.codec_info().short_name.to_string();
    let rate = params.sample_rate.unwrap_or(0);
    let tb = track.time_base;

    let mut target_frame: Option<i64> = None;
    if let Some(s) = seek_s {
        let secs = s.trunc() as i64;
        let nanos = (s.fract() * 1e9).round() as u32;
        let to = Time::try_new(secs, nanos).ok_or("bad time")?;
        let seeked = format
            .seek(
                SeekMode::Accurate,
                SeekTo::Time {
                    time: to,
                    track_id: Some(track.id),
                },
            )
            .map_err(|e| format!("seek: {e}"))?;
        decoder.reset();
        target_frame = Some(ts_to_frames(seeked.required_ts, tb, rate));
    }

    let mut left = Vec::new();
    let mut interleaved: Vec<f32> = Vec::new();
    let mut channels = 0;
    let mut decode_errors = 0;
    loop {
        let packet = match format.next_packet() {
            Ok(Some(p)) => p,
            Ok(None) => break,
            Err(Error::ResetRequired) => return Err("ResetRequired".into()),
            Err(Error::IoError(e)) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => return Err(format!("next_packet: {e}")),
        };
        if packet.track_id != track.id {
            continue;
        }
        let pts = ts_to_frames(packet.pts, tb, rate);
        match decoder.decode(&packet) {
            Ok(buf) => {
                channels = buf.spec().channels().count();
                interleaved.resize(buf.samples_interleaved(), 0.0);
                buf.copy_to_slice_interleaved(&mut interleaved);
                let frames = interleaved.len() / channels.max(1);
                // Frames of this packet that precede the seek target.
                let skip = match target_frame {
                    Some(t) => (t - pts).clamp(0, frames as i64) as usize,
                    None => 0,
                };
                left.extend(interleaved.chunks(channels).skip(skip).map(|f| f[0]));
            }
            Err(Error::DecodeError(_)) => decode_errors += 1,
            Err(e) => return Err(format!("decode: {e}")),
        }
    }
    Ok(Decoded {
        codec,
        rate,
        channels,
        left,
        delay: track.delay,
        padding: track.padding,
        num_frames: track.num_frames,
        decode_errors,
    })
}

/// Best lag such that decoded[ref_start + lag + i] ~ reference[ref_start + i], by normalised
/// cross-correlation, and the SNR at that lag. Positive lag = decoded has extra leading frames.
fn align(dec: &[f32], reference: &[f32], ref_start: usize, win: usize, max_lag: i64) -> (i64, f64) {
    let r = &reference[ref_start..ref_start + win];
    let window = |lag: i64| {
        let base = ref_start as i64 + lag;
        (base >= 0 && base as usize + win <= dec.len())
            .then(|| &dec[base as usize..base as usize + win])
    };
    let mut best = (0i64, f64::MIN);
    for lag in -max_lag..=max_lag {
        let Some(d) = window(lag) else { continue };
        let (mut xy, mut yy) = (0.0f64, 0.0f64);
        for (a, b) in r.iter().zip(d) {
            xy += *a as f64 * *b as f64;
            yy += *b as f64 * *b as f64;
        }
        let c = xy / yy.sqrt().max(1e-12);
        if c > best.1 {
            best = (lag, c);
        }
    }
    let Some(d) = window(best.0) else {
        return (i64::MIN, f64::NAN);
    };
    let (mut sig, mut err) = (0.0f64, 0.0f64);
    for (a, b) in r.iter().zip(d) {
        sig += (*a as f64).powi(2);
        err += (*a as f64 - *b as f64).powi(2);
    }
    (best.0, 10.0 * (sig / err.max(1e-20)).log10())
}

fn main() {
    let dir = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| "fixtures".into()));
    let reference = decode(&dir.join("ref_f32.wav"), true, None).expect("reference");
    let expected = reference.left.len();
    let sr = reference.rate as usize;
    println!("# Symphonia {} spike results\n", "0.6.1");
    println!("Reference: {} frames @ {} Hz.\n", expected, sr);
    println!(
        "Lag = leading frames relative to the reference (0 = encoder delay fully removed), from"
    );
    println!(
        "cross-correlation of 1 s of the left channel (0.5..1.5 s). SNR at best lag (lossy codecs: ~15-40 dB).\n"
    );
    println!(
        "| file | codec | ok | frames (gapless) | diff vs ref | lag gapless | SNR dB | frames (no gapless) | lag no gapless | track delay / padding / num_frames | decode errs |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|---|");
    for f in FILES {
        let p = dir.join(f);
        match (decode(&p, true, None), decode(&p, false, None)) {
            (Ok(g), Ok(ng)) => {
                let (lag, snr) = align(&g.left, &reference.left, sr / 2, sr, 8192);
                let (lag_ng, _) = align(&ng.left, &reference.left, sr / 2, sr, 8192);
                println!(
                    "| {} | {} {}Hz {}ch | yes | {} | {:+} | {:+} | {:.1} | {} | {:+} | {:?} / {:?} / {:?} | {} |",
                    f,
                    g.codec,
                    g.rate,
                    g.channels,
                    g.left.len(),
                    g.left.len() as i64 - expected as i64,
                    lag,
                    snr,
                    ng.left.len(),
                    lag_ng,
                    g.delay,
                    g.padding,
                    g.num_frames,
                    g.decode_errors
                );
            }
            (Err(e), _) | (_, Err(e)) => {
                println!("| {f} | | **no** | {e} | | | | | | | |");
            }
        }
    }

    println!(
        "\n## Seek to 5.000 s (SeekMode::Accurate, frames before required_ts discarded by packet pts)\n"
    );
    println!("Lag = first decoded frame vs reference frame 240000 (0 = sample-accurate).\n");
    println!("| file | ok | lag (frames) | SNR dB | frames after seek |");
    println!("|---|---|---|---|---|");
    for f in SEEK_FILES {
        match decode(&dir.join(f), true, Some(5.0)) {
            Ok(d) => {
                // Treat the seeked stream as if it started at reference frame 5*sr.
                let mut padded = vec![0.0f32; 5 * sr];
                padded.extend_from_slice(&d.left);
                let (lag, snr) = align(&padded, &reference.left, 5 * sr + sr / 4, sr / 2, 8192);
                println!(
                    "| {} | yes | {:+} | {:.1} | {} |",
                    f,
                    lag,
                    snr,
                    d.left.len()
                );
            }
            Err(e) => println!("| {f} | **no**: {e} | | | |"),
        }
    }
}
