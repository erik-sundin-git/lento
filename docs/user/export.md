<!-- SPDX-License-Identifier: GPL-3.0-or-later -->
# Export

Export writes a file with the speed, pitch, EQ and (optionally) volume you hear. It runs the
same processing as playback. Open it with `Ctrl+E` (File > Export...), which shows the
**Export** tab of the drawer.

## Window
1. **Format:** WAV 16-bit, 24-bit or 32-bit float; FLAC 16-bit or 24-bit; Ogg Vorbis; Opus; MP3
   (only in builds that include the MP3 encoder). Lossy formats show their quality control:
   Ogg quality 0 to 10, Opus bitrate 32 to 256 kbit/s, MP3 VBR quality 0 (best) to 9.
2. **Range:** *Whole song*, *A-B range* or *Loop x N* (N passes, 1 to 99; the gap, count-in and
   pre-roll are the ones set for practice). The last two need a loop.
3. **Fade in s** and **Fade out s**: 0 to 30 seconds.
4. **Normalise peak to** a level in dBFS, if you want it.
5. **Apply volume to export:** off by default, so the file has full level.
6. **Sample rate:** the song's own, or a rate you choose.
7. **Name** and **Folder**: the name template can use `{stem} {ext} {speed} {pitch} {marker}
   {loop} {n}`; the folder is next to the song unless you set one (**Browse...**).
8. **Start export**. A progress bar shows the work and **Cancel export** stops it. If the file
   exists you are asked to **Replace** it or **Keep it**.

If the song has been split into stems ([stems](stems.md)), the export uses the current stem mix.

## Command line
```
lento render in.flac -o out.wav --speed 70%
lento render in.flac -o out.flac --speed 70% --pitch -2 --bits 24
lento render in.mp3 -o part.ogg --loop 1:10-1:25 --repeat 4 --gap 1b
lento render in.flac -o out.opus --bitrate 96k --fade-out 3 --normalize
lento render in.flac -o out.wav --speed 60% --loop @solo --trainer --trainer-start 60 \
  --trainer-target 100 --trainer-step 5 --trainer-every 2
```
Useful options (`lento render --help` lists all):
- `-o`: output file (`-` for stdout); the format follows the extension, or use `-t wav|flac|ogg|opus|mp3`.
- `--speed` (a list such as `60,70,85` gives one file per speed), `--pitch -2`, `--formant` /
  `--no-formant`.
- `--range A-B`, `--from`, `--to` pick a section; `--loop` with `--repeat N`, `--pre-roll`,
  `--gap`, `--count-in`.
- `--eq`, `--eq-preset`, `--preamp`, `--gain`, `--channel`, `--balance`, `--bypass`.
- `--fade-in`, `--fade-out`, `--normalize[=DB]`, `--loudness[=LUFS]`.
- `--bits 16|24|32f`, `--dither tpdf|none`, `--rate HZ`, `--tags copy|none`.
- `--split-markers`: one file per marker region, into the `-o` directory.
- `--stems "bass=off,vocals=solo"`: render a mix of cached stems.
- `-y` overwrite, `--dry-run` print the settings and file name without rendering, `--json`
  machine-readable output.

Render many files with the same settings:
```
lento batch "songs/*.mp3" --out-dir slow --speed 70% -t flac
```
The default output name is `{stem}-{speed}.{ext}`; change it with `--name-template`.

Defaults for bit depth and dither can be set in the config file (`[render]`, see
[config.md](config.md)).
