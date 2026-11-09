#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
# Generates the spike-2 decode fixtures from a 10 s synthetic signal (nothing is committed).
# Usage: nix develop -c ./gen-fixtures.sh [out_dir]   (default: ./fixtures)
#
# Reference signal, 48 kHz stereo, 10.000 s = 480000 frames:
#   L = 0.3 sin(440 Hz) + 0.3 linear chirp 100->5100 Hz + a click (0.6) at frame 48000
#   R = 0.3 sin(660 Hz) + 0.3 the same chirp
# The chirp makes cross-correlation unambiguous; 48 kHz avoids resampling for Opus.
set -euo pipefail
out="${1:-fixtures}"
mkdir -p "$out"
cd "$out"

ff() { ffmpeg -hide_banner -loglevel error -y "$@"; }

chirp='0.3*sin(2*PI*(100*t+250*t*t))'
ff -f lavfi -i "aevalsrc=exprs='0.3*sin(2*PI*440*t)+${chirp}+0.6*eq(n\,48000)|0.3*sin(2*PI*660*t)+${chirp}':s=48000:d=10" \
   -c:a pcm_f32le ref_f32.wav

ff -i ref_f32.wav -c:a pcm_s16le wav16.wav
ff -i ref_f32.wav -c:a pcm_s24le wav24.wav
ff -i ref_f32.wav -c:a flac flac.flac
ff -i ref_f32.wav -c:a pcm_s16be aiff.aiff
ff -i ref_f32.wav -c:a libmp3lame -b:a 192k mp3_cbr.mp3
ff -i ref_f32.wav -c:a libmp3lame -q:a 2 mp3_vbr.mp3
ff -i ref_f32.wav -c:a libvorbis -q:a 5 vorbis.ogg
ff -i ref_f32.wav -c:a libopus -b:a 128k opus.opus
ff -i ref_f32.wav -c:a aac -b:a 192k aac_lc.m4a
ff -i ref_f32.wav -c:a alac alac.m4a
ff -i ref_f32.wav -c:a aac -b:a 192k -f adts aac_lc_adts.aac
# HE-AAC (v1, SBR): FFmpeg's native encoder is LC-only, so use the standalone FDK CLI.
fdkaac --silent -p 5 -b 64000 -o he_aac.m4a wav16.wav
# Video container: black H.264 track + AAC-LC audio.
ff -f lavfi -i color=c=black:s=320x240:r=25:d=10 -i ref_f32.wav \
   -c:v libx264 -pix_fmt yuv420p -c:a aac -b:a 192k -shortest video_aac.mp4
# Extra: Opus and Vorbis in Matroska/WebM.
ff -i ref_f32.wav -c:a libopus -b:a 128k opus.webm
ff -i ref_f32.wav -c:a libvorbis -q:a 5 vorbis.mka

ls -l
