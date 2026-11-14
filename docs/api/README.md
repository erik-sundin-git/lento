# Context packs

A pack is a short, hand-checked summary of one crate's public API, invariants and gotchas.
Read the pack INSTEAD of the crate's `src/`; open the source only if the pack is not enough.
Signatures are copied from the code. If a pack and the source disagree, the source wins; fix the pack.
- [types.md](types.md): `slowdown-types`, Speed/Pitch/Time/Quality values and the shared parsers.
- [config.md](config.md): `slowdown-config`, layered settings (flag > env > session > file > default).
- [dsp.md](dsp.md): `slowdown-dsp`, the `Stretcher` trait, `warm_up` and the Rubber Band engine.
- [audio-out.md](audio-out.md): `slowdown-audio-out`, `AudioOutput` with cpal and null backends.
- [decode.md](decode.md): `slowdown-decode`, file to gapless `Pcm`, `Cursor`, background decode.
- [session.md](session.md): `slowdown-session`, per-song session model and atomic store (JSON, corruption recovery, read-only newer versions).
- [testkit.md](testkit.md): `slowdown-testkit`, dev-only signals, measurements, fixtures, alloc checks.
- [analysis.md](analysis.md): `slowdown-analysis`, waveform min/max peaks (no dependencies).
- [render.md](render.md): `slowdown-render`, offline `render`/`export` to WAV and FLAC (dither, tags, range, cancel, naming).
- [control.md](control.md): `slowdown-control`, toolkit-free actions and frontend logic shared by GUI and TUI (stub).
