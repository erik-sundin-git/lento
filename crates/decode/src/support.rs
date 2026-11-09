// SPDX-License-Identifier: GPL-3.0-or-later
//! Which container/codec pairs we decode, and the codec registry.
//!
//! Opus decodes through `symphonia-adapter-libopus` (ADR 0002), registered in [`codecs`].

use std::sync::OnceLock;

use symphonia::core::codecs::audio::AudioCodecParameters;
use symphonia::core::codecs::audio::well_known::CODEC_ID_AAC;
use symphonia::core::codecs::audio::well_known::profiles::{
    CODEC_PROFILE_AAC_HE, CODEC_PROFILE_AAC_HE_V2,
};
use symphonia::core::codecs::registry::CodecRegistry;
use symphonia::core::formats::FormatId;
use symphonia::core::formats::well_known::FORMAT_ID_MKV;

use crate::ErrorKind;

/// Symphonia's built-in decoders plus libopus.
pub(crate) fn codecs() -> &'static CodecRegistry {
    static REG: OnceLock<CodecRegistry> = OnceLock::new();
    REG.get_or_init(|| {
        let mut r = CodecRegistry::new();
        symphonia::default::register_enabled_codecs(&mut r);
        r.register_audio_decoder::<symphonia_adapter_libopus::OpusDecoder>();
        r
    })
}

/// Codecs whose delay and padding are removed by Symphonia, the decoder or `trim.rs` (ADR 0002
/// coverage table). Opus: the adapter drops the `OpusHead` pre-skip, and the Ogg reader
/// the end padding from the last granule position.
const SUPPORTED: &[&str] = &["flac", "alac", "mp3", "vorbis", "opus", "aac"];

/// Refuse what would decode wrongly. `codec` is the decoder's short name; `container_rate`
/// the track's rate as the container states it (the MP4 media timescale), if known.
pub(crate) fn check(
    container: FormatId,
    params: &AudioCodecParameters,
    codec: Option<&str>,
    container_rate: Option<u32>,
) -> Result<(), ErrorKind> {
    if params.codec == CODEC_ID_AAC
        && (is_he_aac(params) || implicit_sbr(params, &[params.sample_rate, container_rate]))
    {
        return Err(ErrorKind::HeAac);
    }
    if container == FORMAT_ID_MKV {
        return Err(ErrorKind::NotYetSupported(
            "Matroska/WebM (end-padding trim arrives in M1-04b)",
        ));
    }
    match codec {
        Some(c) if c.starts_with("pcm_") || SUPPORTED.contains(&c) => Ok(()),
        Some(c) => Err(ErrorKind::UnsupportedCodec(c.to_string())),
        None => Err(ErrorKind::UnsupportedCodec(format!("{:?}", params.codec))),
    }
}

/// Implicit SBR (no signalling in the config at all): the decoder runs at the config's core
/// rate, half the rate the sample entry or the container (`stated`) gives. Raw ADTS states
/// only the core rate, so there it stays undetectable without an SBR decoder; the decode
/// loop still refuses a decoded rate that differs from [`AudioCodecParameters::sample_rate`].
fn implicit_sbr(params: &AudioCodecParameters, stated: &[Option<u32>]) -> bool {
    let core = params.extra_data.as_deref().and_then(asc_core_rate);
    core.is_some_and(|c| stated.iter().flatten().any(|&s| s == 2 * c))
}

/// The sampling frequency of an AudioSpecificConfig (ISO 14496-3 Table 1.18).
fn asc_core_rate(asc: &[u8]) -> Option<u32> {
    const RATES: [u32; 13] = [
        96_000, 88_200, 64_000, 48_000, 44_100, 32_000, 24_000, 22_050, 16_000, 12_000, 11_025,
        8_000, 7_350,
    ];
    let mut r = Bits { data: asc, pos: 0 };
    r.object_type()?;
    match r.read(4)? {
        0xf => r.read(24),
        i => RATES.get(i as usize).copied(),
    }
}

/// HE-AAC v1/v2, from the profile or the AudioSpecificConfig (ISO 14496-3 §1.6.2.1):
/// explicit hierarchical signalling (object type 5 = SBR, 29 = PS) or backward-compatible
/// signalling (an LC config followed by the `0x2b7` sync extension with SBR present, as
/// `fdkaac` writes it; Symphonia then reports LC at the half rate). Fully implicit SBR (no
/// extension at all) is caught by [`implicit_sbr`] instead.
pub(crate) fn is_he_aac(params: &AudioCodecParameters) -> bool {
    if matches!(params.profile, Some(p) if p == CODEC_PROFILE_AAC_HE || p == CODEC_PROFILE_AAC_HE_V2)
    {
        return true;
    }
    params
        .extra_data
        .as_deref()
        .and_then(asc_signals_sbr)
        .unwrap_or(false)
}

/// `None` when the config is too short or uses features we do not parse.
fn asc_signals_sbr(asc: &[u8]) -> Option<bool> {
    let mut r = Bits { data: asc, pos: 0 };
    let aot = r.object_type()?;
    if aot == 5 || aot == 29 {
        return Some(true);
    }
    if r.read(4)? == 0xf {
        r.read(24)?; // explicit sampling frequency
    }
    let channel_config = r.read(4)?;
    // GASpecificConfig, for the plain object types only (Main, LC, SSR, LTP).
    if !(1..=4).contains(&aot) || channel_config == 0 {
        return None;
    }
    r.read(1)?; // frameLengthFlag
    if r.read(1)? == 1 {
        r.read(14)?; // coreCoderDelay
    }
    if r.read(1)? == 1 {
        r.read(1)?; // extensionFlag3
    }
    if r.read(11)? != 0x2b7 {
        return Some(false);
    }
    Some(r.object_type()? == 5 && r.read(1)? == 1)
}

/// MSB-first bit reader.
struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
}

impl Bits<'_> {
    fn read(&mut self, n: usize) -> Option<u32> {
        let mut v = 0;
        for _ in 0..n {
            let byte = *self.data.get(self.pos / 8)?;
            v = (v << 1) | u32::from((byte >> (7 - self.pos % 8)) & 1);
            self.pos += 1;
        }
        Some(v)
    }

    fn object_type(&mut self) -> Option<u32> {
        match self.read(5)? {
            31 => Some(32 + self.read(6)?),
            t => Some(t),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use symphonia::core::formats::well_known::FORMAT_ID_WAVE;

    fn aac(asc: &[u8]) -> AudioCodecParameters {
        let mut p = AudioCodecParameters::new();
        p.for_codec(CODEC_ID_AAC).with_extra_data(asc.into());
        p
    }

    #[test]
    fn he_aac_is_detected_from_the_config() {
        assert!(is_he_aac(&aac(&[0x2b, 0x92, 0x08, 0x00])), "AOT 5 (SBR)");
        assert!(is_he_aac(&aac(&[0xeb, 0x8a, 0x08, 0x00])), "AOT 29 (PS)");
        // fdkaac -p 5: LC at 24 kHz + sync extension 0x2b7, SBR present.
        assert!(
            is_he_aac(&aac(&[0x13, 0x10, 0x56, 0xe5, 0x98])),
            "backward compatible"
        );
        // ffmpeg's LC encoder: same extension with SBR explicitly absent.
        assert!(
            !is_he_aac(&aac(&[0x11, 0x90, 0x56, 0xe5, 0x00])),
            "LC, no SBR"
        );
        assert!(!is_he_aac(&aac(&[0x11, 0x90])), "AOT 2 (LC)");
        assert!(!is_he_aac(&aac(&[])), "empty config");
    }

    #[test]
    fn he_aac_is_refused_also_when_implicit() {
        let he = check(FORMAT_ID_WAVE, &aac(&[0x2b, 0x92]), Some("aac"), None);
        assert!(matches!(he, Err(ErrorKind::HeAac)));
        // LC at 24 kHz, no extension: fine at 24 kHz, implicit SBR if anything says 48 kHz.
        let mut lc = aac(&[0x13, 0x10]);
        lc.with_sample_rate(24_000);
        assert!(check(FORMAT_ID_WAVE, &lc, Some("aac"), Some(24_000)).is_ok());
        assert!(check(FORMAT_ID_WAVE, &lc, Some("aac"), None).is_ok());
        let by_container = check(FORMAT_ID_WAVE, &lc, Some("aac"), Some(48_000));
        assert!(matches!(by_container, Err(ErrorKind::HeAac)));
        lc.with_sample_rate(48_000);
        let by_entry = check(FORMAT_ID_WAVE, &lc, Some("aac"), Some(48_000));
        assert!(matches!(by_entry, Err(ErrorKind::HeAac)));
        assert_eq!(asc_core_rate(&[0x11, 0x90]), Some(48_000));
    }
}
