// SPDX-License-Identifier: GPL-3.0-or-later
//! Export effects (SPEC-EXP-001 AC1 with effects, EXP-003 AC1, EXP-004, EXP-022, EXP-002).
//! Signals are generated; no committed audio.
#![allow(clippy::unwrap_used)] // Tests panic on purpose.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use lento_decode::{Pcm, open};
use lento_dsp::stretch::{LIVE_BLOCK, build_live};
use lento_dsp::{Chain, Source, SourceRead};
use lento_render::*;
use lento_testkit::{measure, signal};
use lento_types::{Pitch, Quality, Speed};

const SR: u32 = 48_000;

fn dir(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("render-fx")
        .join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn pcm_of(dir: &Path, data: &[f32]) -> Pcm {
    let path = dir.join("in.wav");
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: SR,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    for s in data {
        w.write_sample(*s).unwrap();
    }
    w.finalize().unwrap();
    open(&path).unwrap().decode(|_| {}).unwrap()
}

/// Broadband stereo (clicks plus tones) with different content in each ear.
fn pattern(secs: f64) -> Vec<f32> {
    signal::stereo_pattern(SR, secs)
}

fn tones(secs: f64) -> Vec<f32> {
    let l = signal::sine(SR, secs, 440.0, 0.4);
    let r = signal::sine(SR, secs, 660.0, 0.4);
    signal::interleave(&[&l, &r])
}

fn go(pcm: &Pcm, s: &Settings) -> Rendered {
    render(pcm, s, &AtomicBool::new(false), &mut |_| {}).unwrap()
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0, |m, v| m.max(v.abs()))
}

fn bass_boost() -> Effects {
    let mut e = Effects::default();
    e.eq_bands[0] = 9.0;
    e.eq_bands[1] = 6.0;
    e.eq_bands[6] = -6.0;
    e.eq_preamp_db = -3.0;
    e
}

struct VecSource {
    data: Vec<f32>,
    pos: usize,
}

impl Source for VecSource {
    fn read(&mut self, out: &mut [f32]) -> SourceRead {
        let n = out.len().min(self.data.len() - self.pos);
        if n == 0 {
            return SourceRead::End;
        }
        out[..n].copy_from_slice(&self.data[self.pos..self.pos + n]);
        self.pos += n;
        SourceRead::Frames(n / 2)
    }
}

/// Live playback as the engine drives it: a warmed `build_live` stretcher, the same setters
/// in the same order, 512-frame callbacks, start latency dropped. A full-channel engine
/// even for `left`/`mono` (live swaps in a one-channel one).
fn live(data: &[f32], pct: f64, e: &Effects) -> Vec<f32> {
    let st = build_live(SR, 2, Quality::Best).unwrap();
    let mut c = Chain::new(
        VecSource {
            data: data.to_vec(),
            pos: 0,
        },
        st,
    );
    let speed = Speed::from_percent(pct).value;
    c.set_speed(speed);
    c.set_eq_bands(&e.eq_bands);
    c.set_eq_preamp(e.eq_preamp_db);
    c.set_channel_mode(e.channel_mode);
    c.set_balance(e.balance);
    c.set_mono_processing(e.mono);
    let want = (data.len() as f64 / 2.0 / speed.ratio()).round() as usize;
    let delay = c.latency_frames();
    let mut out = vec![0.0f32; 2 * (want + delay)];
    let mut got = 0;
    while got < want + delay {
        let n = LIVE_BLOCK.min(want + delay - got);
        let r = c.process(&mut out[2 * got..2 * (got + n)]);
        got += r.frames;
        if r.ended {
            break;
        }
    }
    out.drain(..2 * delay);
    out.truncate(2 * want);
    out
}

#[test]
fn spec_exp_001_ac1_effects_match_live_playback() {
    let d = dir("live");
    let data = pattern(4.0);
    let pcm = pcm_of(&d, &data);
    let cases: [(&str, f64, Effects); 3] = [
        (
            "eq+mono",
            70.0,
            Effects {
                channel_mode: ChannelMode::Mono,
                ..bass_boost()
            },
        ),
        (
            "eq+balance",
            100.0,
            Effects {
                balance: 40.0,
                ..bass_boost()
            },
        ),
        (
            "eq+left 80%",
            80.0,
            Effects {
                channel_mode: ChannelMode::Left,
                ..bass_boost()
            },
        ),
    ];
    for (name, pct, e) in cases {
        let s = Settings {
            speed: Speed::from_percent(pct).value,
            effects: e,
            ..Settings::default()
        };
        let r = go(&pcm, &s);
        let a = live(&data, pct, &e);
        assert_eq!(r.frames(), a.len() / 2, "{name}: length");
        for ch in 0..2 {
            let t = measure::null_test(
                &signal::channel(&r.samples, 2, ch),
                &signal::channel(&a, 2, ch),
                SR as usize,
            )
            .unwrap();
            assert!(
                t.residual_dbfs <= -60.0,
                "{name} ch{ch}: {:.1} dBFS",
                t.residual_dbfs
            );
        }
    }
}

/// SPEC-PLAY-030 AC6: formant preservation reaches the export's stretcher (off by default).
#[test]
fn formant_preservation_changes_a_pitch_shifted_export_only_when_on() {
    let d = dir("formant");
    let pcm = pcm_of(&d, &pattern(2.0));
    let with = |formant| {
        let s = Settings {
            pitch: Pitch::from_cents(500).value,
            effects: Effects {
                formant,
                ..Effects::default()
            },
            ..Settings::default()
        };
        go(&pcm, &s).samples
    };
    let (off, off2, on) = (with(false), with(false), with(true));
    assert_eq!(off, off2, "off is deterministic");
    assert_ne!(off, on, "on changes the stretcher's output");
}

#[test]
fn spec_exp_003_ac1_balance_channel_mode_and_eq_apply() {
    let d = dir("apply");
    let pcm = pcm_of(&d, &tones(2.0));
    let ear = |r: &Rendered, ch| {
        signal::channel(&r.samples, 2, ch)[SR as usize / 2..SR as usize].to_vec()
    };
    let base = go(&pcm, &Settings::default());
    // Left: both ears hear the left channel.
    let left = go(
        &pcm,
        &Settings {
            effects: Effects {
                channel_mode: ChannelMode::Left,
                ..Effects::default()
            },
            ..Settings::default()
        },
    );
    let (l0, l1) = (ear(&left, 0), ear(&left, 1));
    let diff = l0
        .iter()
        .zip(&l1)
        .fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    assert!(diff < 1e-3, "ears differ by {diff}");
    assert!((measure::rms_dbfs(&l1) - measure::rms_dbfs(&ear(&base, 0))).abs() < 0.3);
    // Balance +100 (AC1 formula): the right channel in both ears.
    let bal = go(
        &pcm,
        &Settings {
            effects: Effects {
                balance: 100.0,
                ..Effects::default()
            },
            ..Settings::default()
        },
    );
    assert!(peak(&ear(&bal, 1)) > 0.3);
    let d = ear(&bal, 0)
        .iter()
        .zip(ear(&bal, 1))
        .fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
    assert!(
        d < 1e-3,
        "balance +100 plays the right channel in both ears: {d}"
    );
    // EQ: +9 dB at 440 Hz-ish bands changes the level of the left tone.
    let mut e = Effects::default();
    e.eq_bands[4] = 12.0; // 250 Hz peak is below, 500 Hz band below
    e.eq_bands[5] = 12.0;
    let eq = go(
        &pcm,
        &Settings {
            effects: e,
            ..Settings::default()
        },
    );
    let gain = measure::rms_dbfs(&ear(&eq, 0)) - measure::rms_dbfs(&ear(&base, 0));
    assert!(gain > 3.0, "EQ changed the level by only {gain:.1} dB");
    // The first sample is the start of the song at every setting: length unchanged.
    for r in [&left, &bal, &eq] {
        assert_eq!(r.frames(), base.frames());
    }
}

#[test]
fn spec_exp_004_volume_only_with_gain() {
    let d = dir("gain");
    let pcm = pcm_of(&d, &tones(1.0));
    let rms = |s: &Settings| {
        let r = go(&pcm, s);
        measure::rms_dbfs(&signal::channel(&r.samples, 2, 0)[4800..43_200])
    };
    let base = rms(&Settings::default());
    let fx = |g| Settings {
        effects: Effects {
            gain_db: g,
            ..Effects::default()
        },
        ..Settings::default()
    };
    assert!((rms(&fx(None)) - base).abs() < 0.01);
    assert!((rms(&fx(Some(0.0))) - base).abs() < 0.05);
    assert!((rms(&fx(Some(-6.0))) - (base - 6.0)).abs() < 0.1);
}

#[test]
fn spec_exp_022_ac1_fades_have_their_length_and_shape() {
    let d = dir("fade");
    let data: Vec<f32> = vec![0.5; 2 * SR as usize * 4];
    let pcm = pcm_of(&d, &data);
    let plain = go(&pcm, &Settings::default());
    let s = Settings {
        effects: Effects {
            fade_in_secs: 1.0,
            fade_out_secs: 2.0,
            ..Effects::default()
        },
        ..Settings::default()
    };
    let r = go(&pcm, &s);
    assert_eq!(r.frames(), plain.frames(), "length unchanged by fades");
    let l = signal::channel(&r.samples, 2, 0);
    let p = signal::channel(&plain.samples, 2, 0);
    let n = l.len();
    assert!(l[0].abs() < 1e-3 && l[n - 1].abs() < 1e-3);
    // Monotonic ramps, reaching full level exactly at the fade lengths.
    assert!(l[..SR as usize].windows(2).all(|w| w[1] >= w[0]));
    assert!(l[n - 2 * SR as usize..].windows(2).all(|w| w[1] <= w[0]));
    assert_eq!(l[SR as usize], p[SR as usize]);
    assert_eq!(l[n - 2 * SR as usize - 1], p[n - 2 * SR as usize - 1]);
    // Half-way through the raised cosine is half the level.
    assert!((l[SR as usize / 2] / p[SR as usize / 2] - 0.5).abs() < 0.01);
    // A fade longer than the song is clamped; 30 s is the limit.
    let long = Settings {
        effects: Effects {
            fade_in_secs: 99.0,
            ..Effects::default()
        },
        ..Settings::default()
    };
    assert_eq!(go(&pcm, &long).frames(), plain.frames());
}

#[test]
fn spec_exp_022_ac2_normalises_the_peak_after_the_limiter() {
    let d = dir("norm");
    let pcm = pcm_of(&d, &tones(1.0)); // peak 0.4
    for target in [-1.0f32, -6.0] {
        let s = Settings {
            effects: Effects {
                normalize_dbfs: Some(target),
                ..Effects::default()
            },
            ..Settings::default()
        };
        let r = go(&pcm, &s);
        let db = 20.0 * peak(&r.samples).log10();
        assert!((db - target).abs() < 0.1, "peak {db} dBFS, wanted {target}");
        assert_eq!(r.frames(), go(&pcm, &Settings::default()).frames());
    }
    // Loud source and gain: the limiter keeps it at or below 0 dBFS, then it is normalised.
    let s = Settings {
        effects: Effects {
            gain_db: Some(12.0),
            normalize_dbfs: Some(DEFAULT_NORMALIZE_DBFS),
            ..Effects::default()
        },
        ..Settings::default()
    };
    let db = 20.0 * peak(&go(&pcm, &s).samples).log10();
    assert!((db + 1.0).abs() < 0.1, "peak {db}");
}

#[test]
fn spec_exp_002_effects_exports_are_byte_identical() {
    let d = dir("det");
    let pcm = pcm_of(&d, &pattern(1.5));
    let e = Effects {
        channel_mode: ChannelMode::Mono,
        fade_in_secs: 0.2,
        fade_out_secs: 0.2,
        normalize_dbfs: Some(-1.0),
        ..bass_boost()
    };
    for (name, format) in [("a.wav", Format::Wav16), ("a.flac", Format::Flac16)] {
        let mut bytes = Vec::new();
        for i in 0..2 {
            let out = d.join(format!("{i}-{name}"));
            let job = ExportJob {
                pcm: &pcm,
                input_path: None,
                output: &out,
                settings: Settings {
                    speed: Speed::from_percent(80.0).value,
                    pitch: Pitch::from_parts(1, 0).value,
                    effects: e,
                    ..Settings::default()
                },
                format,
                dither: Dither::Tpdf,
                tags: None,
                overwrite: false,
            };
            export(&job, &AtomicBool::new(false), &mut |_| {}).unwrap();
            bytes.push(std::fs::read(&out).unwrap());
        }
        assert!(bytes[0] == bytes[1], "{name} differs");
    }
}

#[test]
fn spec_dsp_040_loudness_reaches_target_and_normalize_wins() {
    let d = dir("loud");
    let l = signal::sine(SR, 5.0, 1000.0, 0.02);
    let pcm = pcm_of(&d, &signal::interleave(&[&l, &l]));
    let with = |loudness_lufs, normalize_dbfs| Settings {
        effects: Effects {
            loudness_lufs,
            normalize_dbfs,
            ..Effects::default()
        },
        ..Settings::default()
    };
    let r = go(&pcm, &with(Some(-16.0), None));
    let l = lento_dsp::loudness::integrated_lufs(&r.samples, 2, SR).unwrap();
    assert!((l + 16.0).abs() < 0.3, "{l}");
    // Off by default; with a peak normalise the gain is not applied twice.
    assert!(peak(&go(&pcm, &Settings::default()).samples) < 0.05);
    let both = go(&pcm, &with(Some(-16.0), Some(-3.0)));
    let norm = go(&pcm, &with(None, Some(-3.0)));
    assert_eq!(both.samples, norm.samples);
}

#[test]
fn spec_dsp_040_silence_gets_no_gain() {
    let d = dir("loud-silent");
    let pcm = pcm_of(&d, &vec![0.0; 2 * SR as usize * 2]);
    let s = Settings {
        effects: Effects {
            loudness_lufs: Some(-16.0),
            ..Effects::default()
        },
        ..Settings::default()
    };
    assert_eq!(peak(&go(&pcm, &s).samples), 0.0);
}
