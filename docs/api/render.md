# lento-render
Export: runs `dsp::Chain` faster than real time over a decoded `Pcm` and writes WAV, FLAC, Ogg Vorbis, Opus or (feature `mp3`) MP3. Package `lento-render` (hound, flacenc, vorbis_rs, opusic-c + ogg). Uses `lento-dsp`, `-decode`, `-types`. SPEC-EXP-001/002/003/010/012/020/031/040.

## Summary
Offline export: runs the same `dsp::Chain` as live playback faster than real time over a decoded `Pcm` and writes WAV, FLAC, Ogg Vorbis, Opus or (cargo feature `mp3`) MP3.
- `export(&ExportJob, &cancel, &mut progress) -> Exported`: render and write the file.
- `render(&Pcm, &Settings, &cancel, &mut progress) -> Rendered`: samples in memory.
- `Settings` (speed, pitch, quality, range, `LoopExport`, `Effects`), `Format::from_path`, `Dither`, `Tags::from_song`, `expand_name` (templates).
- `render::background` (`Running::start`, `poll`): export on a thread with progress updates for the GUI.
- Also: loop export with pre-roll, gaps, count-in and trainer passes; split by markers (`split_regions`).
- Stem mix (M5-07/M5-16, SPEC-DSP-041 AC6): `mix_stems(&StemPcm, &[StemLevel]) -> Pcm` sums the shared 16-bit stems the engine plays (`engine::StemTracks::pcm()`, no second copy) with `dsp::StemMix`; pass it as the song to `render`/`export` (loop export too). `StemPcm` is `lento_dsp::StemPcm`, re-exported.
- Real-time stretch by default, so export matches playback (`dsp::stretch::build_live`); `offline_stretch: true` is opt-in and differs in phase.
- Output length is `round(len / speed)` frames (loop and gap exports are longer); start latency is not in the output.
- Times are seconds of the original song; `Progress` counts output frames.
- Deterministic: same input and settings give byte-identical files (fixed-seed TPDF dither).
- `export` writes a `.part` file and renames it; an error or cancel removes it. An existing output needs `overwrite`; output equal to the input is always refused.
- The whole render is held in memory as f32 (5 min stereo about 165 MB). Opus is always 48 kHz; the file's channel count is kept.
- `cancel` is polled every 100 ms or 4096 frames; a still-running decode is waited on with `Pcm::wait_ready`.
- Depends on: dsp, decode, types (plus hound, flacenc, vorbis_rs, opusic-c). Used by: CLI, GUI.

## Public API (crate root)
```rust
pub fn render(pcm: &Pcm, s: &Settings, cancel: &AtomicBool, progress: &mut dyn FnMut(Progress)) -> Result<Rendered, RenderError>
pub fn export(job: &ExportJob, cancel: &AtomicBool, progress: &mut dyn FnMut(Progress)) -> Result<Exported, RenderError>
pub struct Settings { speed: Speed, pitch: Pitch, quality: Quality, bypass: bool, limiter: bool,
                      range: Option<(Time, Option<Time>)>, offline_stretch: bool, loop_export: Option<LoopExport>, effects: Effects }
                      // Copy, Default (100 %, 0 c, Best, limiter on, real-time stretch)
pub struct LoopExport { region: LoopRegion, passes: u32 /*>=1*/, crossfade_ms: f64, beat_secs: Option<f64>, pre_roll: f64,
                        pre_roll_every_pass: bool, gap: Option<GapLen>, count_in: u8, count_in_every_pass: bool, trainer: Option<TrainerExport> }
                        // Copy; LoopExport::new(region, passes) = no extras, 10 ms crossfade. Same fields as the engine's LoopSettings
pub struct Effects { eq_bands: [f32;10], eq_preamp_db, eq_bypass, channel_mode: ChannelMode /*dsp re-export*/, balance /*+-100*/, mono: bool,
                     gain_db: Option<f32>, fade_in_secs, fade_out_secs /*0..=30*/, normalize_dbfs: Option<f32>, loudness_lufs: Option<f32> /*M4-24: integrated-LUFS gain via dsp::loudness, skipped with normalize_dbfs and for silence, measured after the fades, capped at peak -1 dBFS*/ }
                     // Copy, Default = neutral. Consts: EQ_BANDS, MAX_FADE_SECS, DEFAULT_NORMALIZE_DBFS (-1)
pub struct Rendered { samples: Vec<f32> /*interleaved*/, sample_rate: u32, channels: u16 }  Rendered::frames()
pub struct Progress { done: u64, total: u64 } /*output frames*/  Progress::fraction()
pub enum Format { Wav16, Wav24, Wav32f, Flac16, Flac24, Ogg{quality:u8 /*0..=10*/}, Opus{kbps:u16 /*32..=256*/}, Mp3(Mp3Mode) }
                  Format::{from_path(&Path)->Result /*defaults: Ogg 6, Opus 128*/, extension(), int_bits() /*None for 32f, Ogg, Opus, Mp3*/, DEFAULT_OGG_QUALITY, DEFAULT_OPUS_KBPS}
pub enum Mp3Mode { Vbr(u8 /*0..=9, default 2*/), Cbr(u16 /*128,160,192,224,256,320*/) }
pub enum Dither { Tpdf /*default*/, None }   pub const DITHER_SEED: u64
pub struct ExportJob<'a> { pcm, input_path: Option<&Path>, output: &Path, settings: Settings, format: Format,
                           dither: Dither, tags: Option<Tags>, overwrite: bool }
pub struct Exported { frames: u64, path: PathBuf }
pub struct Tags { title, artist, album: Option<String>, track: Option<u32> }  Tags::{from_song(&SongInfo), with_suffix(speed, pitch)}
pub fn expand_name(template: &str, f: &NameFields) -> Result<String, RenderError>;  pub const DEFAULT_TEMPLATE: &str  // "{stem}-{speed}.{ext}"
pub struct NameFields { stem, ext, speed: Speed, pitch: Pitch, marker: Option<String>, loop_name: Option<String>, n: usize }
pub fn mix_stems(stems: &StemPcm, levels: &[StemLevel]) -> Result<Pcm, RenderError>  // M5-16; shares the buffers, allocates the f32 result
pub fn mix_stems_cancellable(stems, levels, cancel: &AtomicBool) -> Result<Pcm, RenderError>  // M5-20; checks cancel per block, Err(Cancelled); used by the background export (crate-internal path `stems::`, not yet re-exported from lib.rs)
pub use lento_dsp::StemPcm;   // shared immutable 16-bit stems (see dsp.md StemMix)
pub use lento_types::StemLevel;
pub enum RenderError { Cancelled, EmptyRange, SourceStopped, Engine, UnknownFormat, Exists, SameAsInput, Template, Encode, Io }
```

### `render::background` (M4-18; SPEC-EXP-030/040)
`Request { song, out, settings, format, overwrite, stems: Option<(StemPcm, Vec<StemLevel>)> }` (`needs_confirm()`; M5-09b: with `stems` the job calls `mix_stems` on its thread instead of decoding, and opens `song` only for its tags and the same-file check; `Decoding(None)` is sent once; the GUI passes the engine's shared stems and the session mix. `batch` and `start_batch` ignore stems), `Running::start(Request)` (thread `export`: decode, then `export`), `poll() -> Vec<Update>` with `Update::{Decoding(Option<f64>), Progress(0..1), Done(path), Cancelled, Failed(msg)}` (a `Decoding` at the start and every 250 ms during decode, `Progress` about 10/s), `cancel()` (within 1 s, decode job cancelled and joined, no `.part`), `finished()`; drop cancels and joins. On Linux the `export` and batch threads run at nice 5 (`setpriority`, inherited by the decode helper) so playback keeps its CPU (EXP-040 AC3); elsewhere normal priority. `batch(&BatchJob{inputs, dir, format, template, settings, per_input, jobs, overwrite}, &cancel, &on_done) -> Vec<BatchResult>`: a pool of `jobs`, a failing or panicking file never stops the others, loop/range ignored, `{n}` = 1-based index; `per_input` (empty = `settings` for all; else one `Settings` per input, range/loop still ignored) lets the caller apply each file's own session (M4-26; the library reads no sessions). `Settings::out_rate: Option<u32>` resamples the output in `export` (None = source rate). `MP3_AVAILABLE` is true with the `mp3` feature.

## Invariants and contracts
- **Real-time stretch by default, like playback** (ADR 0001 §5 as amended; SPEC-EXP-001 AC1): the stretcher is `dsp::stretch::build_live` (the same warmed instance, `LIVE_BLOCK` = 512 grid and chain setup as the engine's DSP thread), and the chain is driven in whole-block chunks. Render vs null-backend live capture: -67 dBFS (100 %, bypass; the live 5 ms fade-in), -91 dBFS (70 % -2 st best), -72 dBFS (70 % fast).
- `offline_stretch: true` opts into Rubber Band's studied offline mode (block 1024, `study` over the whole range first). Same length and loudness, but a different phase from playback (-16/-5 dBFS residual).
- Output length is exactly `round(len / speed)` frames (`len` = range or song length); with `bypass` it is `len`. Start latency is never in the output: the chain aligns the stretcher (start pad, start delay), the limiter delay `latency_frames()` is dropped, and the frames real-time mode emits after `final` (+3,000 to +10,000 for R3) are truncated.
- Settings are fixed for the whole render. Speed/pitch go on the chain before `study` (offline mode).
- Blocks while the decode is still running (`Pcm::wait_ready`, no busy-spin); cancel is polled every 100 ms there and every 4096 output frames otherwise. Progress is called at the same rate.
- Deterministic: single-threaded FLAC encode, fixed-seed xorshift TPDF dither (+-1 LSB, 16 and 24 bit; none for 32f). Repeated exports are byte-identical.
- Range: 5 ms raised-cosine fade at both ends of the OUTPUT (range only; whole-song export has no fades).
- `export` writes `.<name>.part` next to the output and renames it; error or cancel removes it. `overwrite == false` refuses an existing file (checked before rendering and before rename). Output equal to `input_path` is refused always (paths canonicalised through their parent).
- Tags: WAV gets a `LIST/INFO` chunk (INAM/IART/IPRD/ITRK) appended after `data`; FLAC a VORBIS_COMMENT block. Title gets ` (75.0%, -2 st +15 c)` (typographic minus) unless speed and pitch are neutral.
- **Loop export** (`Settings::loop_export`, overrides `range`; SPEC-EXP-021 AC1/AC2): N passes of A-B through `LoopReader` + the same `Chain` and gap/count-in stage as live. Pre-roll plays before the first pass (every pass with `pre_roll_every_pass`), gaps and count-in as in dsp (a pass is longer by its gap; a count-in is before the start, and before every pass if asked). Output length = playhead-based: the render stops when the playhead reaches B of pass N (last pass does not wrap) and keeps the limiter's delay. Measured within 2 ms of the sum of passes, pre-roll, gaps and count-in at 50/100/150 %. `beat_secs` (grid `beat_len()` or `(B-A)/beats_per_loop`) is needed for gaps in beats and the count-in (None: they do nothing, as live). Errors: `passes == 0` is `EmptyRange`, `offline_stretch` is `Engine`. 5 ms fades at the end, and at the start unless there is a count-in. The source wrapper `PassSource` forwards `take_seam`. **Count-in length:** the pre-roll plays under the count-in clicks, so a count-in adds `count x beat - pre_roll` (pinned in tests/looping.rs). R3 plays A's transient early, so the chain lengthens the lead by `-onset_bias` (6 ms at 50 % R3 finer, 0.4 ms at 150 %); a count-in render is that much longer than SPEC-EXP-021 AC3's nominal (known deviation, measured in `tests/looping.rs`). CLI: the session's `every_pass` sets both every-pass flags. Known limit: a beats gap saved in a session comes back as seconds.
- Channels: the file's channel count is kept (stereo stays stereo, mono stays mono).

- **Ogg/Opus (SPEC-EXP-011 AC1/AC2, ADR 0007):** Vorbis keeps the source rate (`vorbis_rs`, VBR quality = q/10, serial 0x5eed). Opus is always 48 kHz: the render goes through `resample.rs` (offline polyphase windowed sinc), 20 ms frames, OpusHead pre-skip = encoder lookahead, end granule trims the padding, so `lento-decode` returns the exact length (sample-exact, tested). 1 or 2 channels only. Tags are Vorbis comments (TITLE/ARTIST/ALBUM/TRACKNUMBER) with the same title suffix. Out-of-range quality/bitrate gives `Encode`. Both encoders are byte-identical for the same input (tested). `Exported::frames` is the rendered frame count at the source rate (not the 48 kHz count).
- **MP3 (SPEC-EXP-011 AC3, ADR 0007):** `Format::Mp3` always exists, but only encodes with cargo feature `mp3` (`lento-render/mp3`, off by default; the CLI forwards it). Without it `Format::from_path("x.mp3")` and `export` return `Encode("MP3 export needs the `mp3` cargo feature ...")`. LAME with the Xing/LAME header written (placeholder first frame replaced after the flush; a missing header is an `Encode` error) and `FlushGap` (the no-gap flush leaves the stream short of the padding, so the decoded length came out 1,750 frames short), so `lento-decode` returns the exact length (sample-exact, tested). Rates MPEG cannot carry (88.2/96 kHz...) are resampled to 48 kHz. 1 or 2 channels. ID3v2.4 (UTF-8) title/artist/album/track written by hand. Byte-identical for the same input. Test with `cargo test -p lento-render --features mp3`; `cargo xtask check` does not run it: the `--features mp3` CI step is waiting for owner approval (not added).

- **Effects (M4-09; SPEC-EXP-003 AC1, EXP-004, EXP-022):** EQ, channel mode, balance and mono go on the chain with the engine's setters before the first `process` (they snap, no ramp). One-signal settings (left/right/mono, balance +-100, mono) swap in a 1-channel `build_live` stretcher first, like live (not with `offline_stretch`). `gain_db` is `set_volume_db` and only when `Some` (volume is not exported otherwise). Fades (raised cosine, clamped to the output length, after the 5 ms range fades) and peak normalisation (after the limiter and fades, so the final peak is the target, max 0 dBFS) run on the finished samples; both also apply to loop export. Length is never changed. Render vs a full-channel live chain with EQ + mono/left/balance: below -60 dBFS (tests/effects.rs). Engine null-backend capture with EQ + mono/left/balance 40 (`crates/engine/src/audio/render_vs_live.rs`): -96 to -179 dBFS.

- **Trainer export (M4-10; EXP-021 AC4):** `LoopExport::trainer = Some(TrainerExport{start, target, step, every, at_target})` (`::new(start,target,step,every)`, `at_target` default 2) ignores `passes` and `Settings::speed`; `passes()` = steps x every + at_target (uncapped; over `MAX_PASSES` = 999 `render` returns `Engine`), `speed_for_pass(k)` is the live trainer's rule (TRAIN-001 AC3/AC8). The chain's speed is set when the reader's wrap counter moves (no stretcher reset); measured on the 240 BPM click loop at 60-65-70 %: click spacing within 8 ms per pass, total length within 40 ms of the sum. Within 2*CHUNK*speed+16384 song frames of B the loop steps 32 frames (not 4096) so the wrap, and with it the next pass's speed, is seen at once (a 4096 step left the rest of the chunk at the old speed: +0.14 s at 50 to 100 %). Remaining error is the stretcher look-ahead: about -750 frames at 50-75-100 % (-0.05 s in tests/looping.rs, tolerance 70 ms). Wrap seams have no click (tested at 100 and 150 %).
- **Split by markers (EXP-023):** `split_regions(&[Marker{label,time}], duration) -> Vec<SplitRegion{label,from,to}>` (sorted; last region to the end; a lead region labelled `start` only if the first marker is over 1 s; empty regions dropped), `split_names(regions, template, stem, ext, &Settings)` (`{marker}` = label, `{n}` 1-based, duplicate names get `-2`, `-3`), `export_split(&job, &markers, duration, SplitOutput{template, stem, dir}, cancel, &mut |region, Progress|)` runs `export` per region (range replaced, loop export off, `job.output` unused, no `overwrite` = `Exists` on a second run). Progress restarts per file. With no `overwrite` every target is checked before the first render (a second run fails with nothing written). Names are compared ignoring case and `/ \ : * ? " < > |` and control characters become `_` (all name fields). `effects` (fades, normalisation) apply per split file.

## Gotchas
- The whole render is held in memory as f32 (5 min stereo at 70 % is about 165 MB).
- flacenc has no compression level: default settings, block 4096 (SPEC-EXP-010 AC2 "level 5" is not met exactly). flacenc writes the last short block as STREAMINFO min block size, which Symphonia rejects; `flac.rs` patches min = max.
- With `offline_stretch`, RubberBand prints "Cannot set time ratio while studying" on stderr (the chain re-sends speed/pitch to the engine); harmless. Follow-up in dsp.
- No resampling (SPEC-EXP-010 AC4), no trainer export (SPEC-EXP-021 AC4).
- `{ext}` in name templates is the OUTPUT extension. `{speed}` is `75` or `72.5`.

## Typical use
```rust
let pcm = lento_decode::open(path)?.decode(|_| {})?;
let job = ExportJob { pcm: &pcm, input_path: Some(path), output: out, settings, format: Format::from_path(out)?,
                      dither: Dither::Tpdf, tags: Some(Tags::from_song(&info)), overwrite: false };
let cancel = AtomicBool::new(false);
export(&job, &cancel, &mut |p| eprintln!("{:.0}%", p.fraction() * 100.0))?;
```
