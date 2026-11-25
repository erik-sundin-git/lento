# ADR 0007: Export encoders (Ogg Vorbis, Opus, MP3) and no FFmpeg for video

- Status: accepted (owner, 2026-11-25: "approve defaults", M4.md "Needs the owner" items 1–4)
- Date: 2026-11-25

## Context

SPEC-EXP-011 asks for Ogg Vorbis, Opus and MP3 export besides WAV and FLAC (`hound`, `flacenc`, M1). There is no mature pure-Rust encoder for any of the three, so each needs a native library (CLAUDE.md rule 5: an ADR, the owner's approval, a GPL-3-compatible licence). SPEC-PLAY-001 AC2 also names video files "through the FFmpeg feature"; ADR 0002 shows Symphonia already reads the audio track of MP4/MOV/M4V and MKV/WebM.

Requirements: encoders run on the render thread only (never the audio path); output is deterministic where the encoder allows it (SPEC-EXP-002); the build stays reproducible in the flake with no system library downloads; libopus is built once.

## Decision

| format | crate (licence) | native code (licence) | notes |
|---|---|---|---|
| Ogg Vorbis | `vorbis_rs` 0.5.6 (BSD-3-Clause) | aoTuV/Lancer libvorbis + libogg, bundled by `aotuv_lancer_vorbis_sys` / `ogg_next_sys` (BSD-3-Clause) | writes the Ogg container itself; fixed stream serial through `VorbisEncoderBuilder::new_with_serial` |
| Opus | `opusic-c` 1.6.1 (BSD-3-Clause) | libopus through `opusic-sys` 0.7 (BSD-3-Clause), **the same copy the decoder already bundles** (`symphonia-adapter-libopus`, M1) | container written with `ogg` 0.9.2 (BSD-3-Clause, pure Rust); OpusHead/OpusTags written by hand (RFC 7845) |
| MP3 | `mp3lame-encoder` 0.3.0 + `mp3lame-sys` 0.2.0 (LGPL-3.0) | libmp3lame, built from the crate's vendored source (LGPL-2.0-or-later) | **optional feature `mp3` of `slowdown-render`** (off by default, SPEC-EXP-011 AC3), forwarded by `slowdown-cli`; on in the Nix package |
| video input | none | none | **no FFmpeg in M4.** Symphonia covers the audio of MP4/MOV/M4V/MKV/WebM; HE-AAC and WMA stay DEFERRED with the "needs FFmpeg" error of ADR 0002 |

**Deviation from the planning note:** M4.md named the `opus` crate. It links libopus through `audiopus_sys`, a second copy beside the decoder's `opusic-sys` (two copies of the same C symbols in one binary). `opusic-c` is the safe wrapper over `opusic-sys` itself, so there is one libopus, as the approved item 2 intends ("reuse it so there is one copy").

**Licences:** all BSD-3-Clause except the LAME wrappers. LGPL-3.0 (the wrappers) and LGPL-2.0-or-later (libmp3lame) combine with GPL-3.0-or-later; the binary as a whole is GPL-3.0-or-later. `deny.toml` gets crate-scoped exceptions for `mp3lame-encoder` and `mp3lame-sys` only (the global allow list is unchanged), as done for `epaint_default_fonts` in ADR 0006. The MP3 patents have expired.

**No flake change** is needed for the libraries: all three `-sys` crates build their vendored C sources with the `cc`/`cmake` already in the dev shell and the package. The Nix package builds with `--features slowdown-cli/mp3`.

## Consequences

- `render` gains three encoder modules (M4-04: `ogg.rs`, `opus.rs`; M4-06: `mp3.rs`). They take interleaved or planar f32 from the chain on the render thread; nothing reaches the audio callback.
- Opus encodes at 48 kHz only: the render path resamples to 48 kHz (SPEC-EXP-011 AC2) and writes the encoder's lookahead as the OpusHead pre-skip, so our decoder trims it back (rule 4).
- MP3 must write the LAME/Xing header (`set_to_write_vbr_tag`) so the gapless trim makes the decoded length exact.
- `cargo xtask check` runs without the `mp3` feature, so `deny` warns "license exception not encountered" for the two LAME exceptions; harmless. **M4-06** adds a `cargo test -p slowdown-render --features mp3` step to xtask (a CI change: owner approval in that PR).
- Mobile (PLAN M9): Vorbis and Opus are BSD and fine on app stores. LAME (LGPL) needs the usual relinking terms on iOS; the mobile app can drop MP3 export or use the platform encoder. The feature flag keeps that door open.
- FFmpeg can still come later as a separate ADR and cargo feature (system LGPL build from the flake, never a non-free build).

## Evidence

Spike `spikes/encoders/` (outside the workspace; 2026-11-25, laptop, release build): a 2 s 440 Hz stereo sine encoded twice in one process and once more in a second process, bytes compared.

| encoder | settings | size | identical within a process | identical across processes |
|---|---|---|---|---|
| Vorbis (`vorbis_rs`, serial 0x5eed) | 44.1 kHz, quality 0.6 VBR | 11 877 B | yes | yes |
| Opus (`opusic-c` + `ogg`, serial 7) | 48 kHz, 128 kbit/s, 20 ms frames | 32 744 B | yes | yes |
| MP3 (`mp3lame-encoder`) | 44.1 kHz, VBR mtrh, quality "good", VBR tag | 8 948 B | yes | yes |

So all three can meet SPEC-EXP-002 byte-for-byte with fixed settings and serials; the M4-04/06 tests still check by decode round trip first and add a byte-identity test per format. Build: the three `-sys` crates add about one minute to a cold release build (C compiles; 4 cores), 23 crates in the spike's normal-dependency tree, a 2.4 MB (unstripped) spike binary with all three encoders.

`cargo deny --all-features check licenses bans sources`: `bans ok, licenses ok, sources ok` with the two exceptions above. New crates and licences: `vorbis_rs`, `aotuv_lancer_vorbis_sys`, `ogg_next_sys`, `ogg`, `opusic-c` (BSD-3-Clause); `errno` (MIT/Apache-2.0); `tinyvec` (Zlib/Apache-2.0/MIT); `mp3lame-encoder`, `mp3lame-sys` (LGPL-3.0).
