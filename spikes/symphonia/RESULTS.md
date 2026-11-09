# Symphonia 0.6.1 spike results

Reference: 480000 frames @ 48000 Hz.

Captured with `OPUS=1` (registers `symphonia-adapter-libopus` 0.3.0). Without it both Opus files fail with
`decoder: unsupported feature: core (codec): unsupported audio codec`; every other row is identical.
Fixture facts (ffprobe): aac_lc.m4a / video_aac.mp4 carry an MP4 edit list (`elst`, 1024 priming frames);
he_aac.m4a (FDK, HE-AAC v1 SBR) carries `iTunSMPB` (2048 delay, 640 padding); FFmpeg decodes all of them to exactly 480000 frames.

Lag = leading frames relative to the reference (0 = encoder delay fully removed), from
cross-correlation of 1 s of the left channel (0.5..1.5 s). SNR at best lag (lossy codecs: ~15-40 dB).

| file | codec | ok | frames (gapless) | diff vs ref | lag gapless | SNR dB | frames (no gapless) | lag no gapless | track delay / padding / num_frames | decode errs |
|---|---|---|---|---|---|---|---|---|---|---|
| wav16.wav | pcm_s16le 48000Hz 2ch | yes | 480000 | +0 | +0 | 90.5 | 480000 | +0 | None / None / Some(480000) | 0 |
| wav24.wav | pcm_s24le 48000Hz 2ch | yes | 480000 | +0 | +0 | 133.8 | 480000 | +0 | None / None / Some(480000) | 0 |
| flac.flac | flac 48000Hz 2ch | yes | 480000 | +0 | +0 | 133.8 | 480000 | +0 | None / None / Some(480000) | 0 |
| aiff.aiff | pcm_s16be 48000Hz 2ch | yes | 480000 | +0 | +0 | 90.5 | 480000 | +0 | None / None / Some(480000) | 0 |
| mp3_cbr.mp3 | mp3 48000Hz 2ch | yes | 480000 | +0 | +0 | 30.4 | 481536 | +1105 | Some(1105) / Some(431) / Some(480000) | 0 |
| mp3_vbr.mp3 | mp3 48000Hz 2ch | yes | 480000 | +0 | +0 | 42.8 | 481536 | +1105 | Some(1105) / Some(431) / Some(480000) | 0 |
| vorbis.ogg | vorbis 48000Hz 2ch | yes | 480000 | +0 | +0 | 38.1 | 480960 | +128 | Some(128) / Some(832) / Some(480000) | 0 |
| vorbis.mka | vorbis 48000Hz 2ch | yes | 480832 | +832 | +0 | 38.1 | 480960 | +128 | None / None / None | 0 |
| opus.opus | opus 48000Hz 2ch | yes | 480000 | +0 | +0 | 40.3 | 480000 | +0 | Some(312) / Some(648) / Some(480312) | 0 |
| opus.webm | opus 48000Hz 2ch | yes | 480648 | +648 | +0 | 40.3 | 480648 | +0 | None / None / None | 0 |
| aac_lc.m4a | aac 48000Hz 2ch | yes | 481280 | +1280 | +1024 | 40.3 | 481280 | +1024 | None / None / Some(481024) | 0 |
| aac_lc_adts.aac | aac 48000Hz 2ch | yes | 481280 | +1280 | +1024 | 40.3 | 481280 | +1024 | None / None / Some(482304) | 0 |
| he_aac.m4a | aac 24000Hz 2ch | yes | 242688 | -237312 | -6804 | -3.0 | 242688 | -6804 | None / None / Some(242688) | 0 |
| alac.m4a | alac 48000Hz 2ch | yes | 480000 | +0 | +0 | 133.8 | 480000 | +0 | None / None / Some(480000) | 0 |
| video_aac.mp4 | aac 48000Hz 2ch | yes | 481280 | +1280 | +1024 | 40.3 | 481280 | +1024 | None / None / Some(481024) | 0 |

## Seek to 5.000 s (SeekMode::Accurate, frames before required_ts discarded by packet pts)

Lag = first decoded frame vs reference frame 240000 (0 = sample-accurate).

| file | ok | lag (frames) | SNR dB | frames after seek |
|---|---|---|---|---|
| opus.opus | yes | +312 | 41.7 | 240312 |
| wav16.wav | yes | +0 | 90.6 | 240000 |
| flac.flac | yes | +0 | 134.0 | 240000 |
| mp3_cbr.mp3 | yes | +0 | 30.5 | 240000 |
| mp3_vbr.mp3 | yes | +0 | 60.7 | 240000 |
| vorbis.ogg | yes | +0 | 40.0 | 240000 |
| aac_lc.m4a | yes | +1024 | 63.0 | 241280 |
| alac.m4a | yes | +0 | 134.0 | 240000 |
| he_aac.m4a | yes | -7671 | -3.0 | 122688 |
| video_aac.mp4 | yes | +1024 | 63.0 | 241280 |
