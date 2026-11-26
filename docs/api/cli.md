# lento-cli (notes, no library API)
Binary `lento`. Package `lento-cli`; uses engine, render, session, config, control only.

## M4-11 additions
- **Render flags** (`render`, `batch`; effects also on `play`): `-t ogg|opus|mp3`, `--bitrate 128k` (Opus 32-256, MP3 CBR), `--vbr-quality N` (Ogg 0-10, MP3 0-9; named so because `--quality` is the global stretch quality), `--eq "60:+3,1k:-2"`, `--eq-preset`, `--preamp`, `--channel`, `--balance`, `--gain`, `--fade-in/out`, `--normalize[=DB]`, `--loudness[=LUFS]` (default -16, range -40..-5; export only; ignored with `--normalize`), `--repeat`/`--loop-count`, `--trainer[-start|-target|-step|-every]`, `--split-markers`, `--speed 60,70,85` (one output per speed; needs `-o DIR`).
- User EQ presets: `[eq.presets.NAME]` in the config with `bands = [10 numbers]`, `preamp = dB`; they win over built-in keys. Play ignores fades and normalisation (warning).
- **`lento batch INPUTS... --out-dir DIR [-j N] [render flags]`**: `*`/`?` in the file name only; each file uses its own session (`--session` is refused); a failing file never stops the others. An existing output without `-y` is that file's failure. Any failure gives exit 8 (also when all fail), Ctrl-C gives 130 with no partial files; `--json` prints one summary document. Two inputs with the same stem need `{n}` in `--name-template`. Prints `[0/N] starting` once the Ctrl-C handler is installed, then `[k/N] file: ...` per file.
- `session export FILE` / `import FILE PACK|-` (loop packs of `lento-session`), `session edit FILE` ($VISUAL/$EDITOR; invalid JSON is refused).
