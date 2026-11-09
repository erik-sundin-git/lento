# ADR 0002: Decoding with Symphonia, FFmpeg as an optional feature

- Status: accepted (owner, 2026-11-09)
- Date: 2026-11-09

## Context
PLAN.md §2 picks Symphonia (pure Rust, MPL-2.0) as the default decoder and FFmpeg as an optional
cargo feature for "video containers, WMA, HE-AAC and any formats Symphonia lacks". It asked M0
spike 2 to count the gaps, including Opus and M4A. CLAUDE.md rule 4 requires the encoder delay at
the start of each format to be removed when decoding, and the engine needs sample-accurate seeks.

Spike 2 (`spikes/symphonia/`) generated a 10 s, 48 kHz stereo signal with FFmpeg 9.0.2 (sines plus
a chirp plus a click, so cross-correlation is unambiguous), encoded it to 15 fixtures, and decoded each with
**Symphonia 0.6.1** (`features = ["all"]`) to f32. In 0.6 the gapless switch has moved from
`FormatOptions` to `AudioDecoderOptions::gapless` (default on). For each fixture the spike measured
the decoded length, the leading offset against the reference (cross-correlation over ±8192
frames) with gapless on and off, and the result of `SeekMode::Accurate` to 5.000 s.

## Decision
**Keep Symphonia as the default decoder, and keep FFmpeg as an optional feature.** The spike changes
three details of PLAN.md §2:

1. **Opus is a gap in Symphonia itself.** 0.6.1 still has no Opus decoder. Close it with
   `symphonia-adapter-libopus` (MIT/Apache-2.0, wrapping BSD-licensed libopus). It decoded `.opus` with
   exact length and offset. This needs its own dependency approval. Without it, Opus needs FFmpeg.
2. **AAC in MP4/M4A (including AAC audio in mp4 video) decodes but is not trimmed.** Symphonia ignores
   the MP4 edit list, so 1024 priming frames stay at the start and 256 extra frames at the end.
   Our `decode` crate must apply the `elst`/`iTunSMPB` trim itself. That means a small MP4 box
   parse, or a fix sent upstream. Until that exists, AAC-in-MP4 is not "supported" for rule 4. The
   PLAN.md statement that FFmpeg is needed for video containers is only partly right: the
   container and audio decode fine, and only the trim is missing.
3. **HE-AAC needs FFmpeg.** Symphonia decodes only the AAC-LC core at 24 kHz with no SBR, so the
   output is half rate and band-limited. It reports no error, so `decode` must detect SBR/PS and refuse or
   route the file to FFmpeg. `symphonia-adapter-fdk-aac` exists, but the FDK licence is not
   GPL-compatible, so it is ruled out.

Coverage table (✅ = correct with Symphonia; ⚠️ = decodes, our code must fix it; ❌ = needs FFmpeg or adapter):

| Format | Symphonia 0.6.1 | Encoder delay trimmed? | Accurate seek to 5 s | Needs |
|---|---|---|---|---|
| WAV 16/24-bit, AIFF, FLAC, ALAC (.m4a) | ✅ exact length | n/a (lossless) | ✅ 0 frames | — |
| MP3 CBR and VBR (LAME/Xing) | ✅ 480000 frames | ✅ 1105 delay + 431 padding removed | ✅ 0 frames | — |
| Ogg Vorbis | ✅ | ✅ 128 delay + 832 padding | ✅ 0 frames | — |
| Vorbis in Matroska (.mka) | ⚠️ | start yes, **end no** (+832 frames) | not tested | trim the end from the container duration |
| AAC-LC in .m4a / mp4 video | ⚠️ | **no**: +1024 lead, +1280 total | ✅ accurate in the untrimmed timeline (+1024 = priming) | our own `elst` trim (or FFmpeg) |
| AAC-LC raw ADTS (.aac) | ⚠️ | no (no metadata in the format) | not tested | assume 1024 (LC) or FFmpeg |
| HE-AAC v1 in .m4a | ❌ silently wrong (24 kHz core, no SBR) | no (`iTunSMPB` ignored) | n/a | **FFmpeg** |
| Opus (.opus) | ❌ unsupported codec | with libopus adapter: ✅ 312 pre-skip + 648 padding | ⚠️ +312 frames (pre-skip not applied to the seek) | libopus adapter + seek fix, or FFmpeg |
| Opus in WebM | ❌ / adapter ⚠️ end not trimmed (+648) | start yes | not tested | as above |
| WMA, APE and others | not tested (no codec in Symphonia) | | | FFmpeg |

## Consequences
- The default build stays pure Rust for WAV, AIFF, FLAC, ALAC, MP3 and Vorbis: the common
  practice-library formats. The packaging advantage in PLAN.md still holds.
- M1 adds a per-format trim regression test, as PLAN.md already requires. It must cover AAC-in-MP4, because
  Symphonia's default output is 21.3 ms late there. That is exactly the drift rule 4 forbids.
- `decode` must not trust a successful Symphonia decode for AAC. It checks the AAC object type
  or the SBR signalling and the output rate against the container, and sends HE-AAC to FFmpeg, or reports
  "unsupported without the FFmpeg feature".
- Opus needs one of these, decided by the human: (a) an ADR for `symphonia-adapter-libopus` plus libopus
  (BSD-3; bundled build or system lib through the flake), or (b) Opus only with the FFmpeg feature. (a) is
  recommended, because Opus is common for downloaded audio.
- Seeks: decode the whole file to RAM (PLAN.md §2), so container seeks are only needed for
  progressive start. Where they are used, discard up to `required_ts`, and for Ogg Opus also
  apply the pre-skip.
- The FFmpeg feature is still needed for HE-AAC(v2), WMA and other long-tail formats. Packaging as in `t5-a2`
  is unchanged.

## Evidence
Machine: i7-8650U, NixOS. Run: `cd spikes/symphonia && nix develop ../.. -c ./gen-fixtures.sh &&
OPUS=1 nix develop ../.. -c cargo run --release`. Full output: `spikes/symphonia/RESULTS.md`.
The fixtures are generated and not committed (`.gitignore`). HE-AAC is encoded with the standalone
`fdkaac` CLI, added to the devShell only to make this fixture, because FFmpeg's native AAC encoder is
LC-only. Nothing links against FDK.

Reference: 480000 frames. Lag = extra leading frames compared with the reference (0 = delay removed).

| file | frames (gapless) | Δ len | lag gapless | lag no-gapless | track delay / padding |
|---|---|---|---|---|---|
| wav16 / wav24 / flac / aiff / alac.m4a | 480000 | 0 | 0 | 0 | — |
| mp3_cbr (192k) / mp3_vbr (V2) | 480000 | 0 | 0 | +1105 | 1105 / 431 |
| vorbis.ogg | 480000 | 0 | 0 | +128 | 128 / 832 |
| vorbis.mka | 480832 | +832 | 0 | +128 | — |
| opus.opus (libopus adapter) | 480000 | 0 | 0 | 0 | 312 / 648 |
| opus.webm (libopus adapter) | 480648 | +648 | 0 | 0 | — |
| opus.* without adapter | **fails**: "unsupported audio codec" | | | | |
| aac_lc.m4a, video_aac.mp4 | 481280 | +1280 | **+1024** | +1024 | none reported (`elst` present) |
| aac_lc_adts.aac | 481280 | +1280 | +1024 | +1024 | — |
| he_aac.m4a | 242688 @ **24 kHz** | — | — | — | none (`iTunSMPB` present) |

FFmpeg 9.0.2 decodes every one of these files, the AAC and HE-AAC ones included, to exactly 480000 frames.

Seek to 5.000 s (`SeekMode::Accurate`, then frames before `required_ts` dropped by packet pts).
Lag is measured against reference frame 240000:

| file | lag (frames) |
|---|---|
| wav16, flac, alac.m4a, mp3_cbr, mp3_vbr, vorbis.ogg | **0** |
| aac_lc.m4a, video_aac.mp4 | +1024 (same as the untrimmed priming; the seek itself is exact) |
| opus.opus (adapter) | +312 (= pre-skip) |
