# slowdown-render
Offline export: runs `dsp::Chain` faster than real time over a decoded `Pcm` and writes WAV or FLAC. Package `slowdown-render` (hound, flacenc). Uses `slowdown-dsp`, `-decode`, `-types`. SPEC-EXP-001/002/003/010/012/020/031/040.

## Public API (crate root)
```rust
pub fn render(pcm: &Pcm, s: &Settings, cancel: &AtomicBool, progress: &mut dyn FnMut(Progress)) -> Result<Rendered, RenderError>
pub fn export(job: &ExportJob, cancel: &AtomicBool, progress: &mut dyn FnMut(Progress)) -> Result<Exported, RenderError>
pub struct Settings { speed: Speed, pitch: Pitch, quality: Quality, bypass: bool, limiter: bool,
                      range: Option<(Time, Option<Time>)> }   // Copy, Default (100 %, 0 c, Best, limiter on)
pub struct Rendered { samples: Vec<f32> /*interleaved*/, sample_rate: u32, channels: u16 }  Rendered::frames()
pub struct Progress { done: u64, total: u64 } /*output frames*/  Progress::fraction()
pub enum Format { Wav16, Wav24, Wav32f, Flac16, Flac24 }   Format::{from_path(&Path)->Result, extension(), int_bits()}
pub enum Dither { Tpdf /*default*/, None }   pub const DITHER_SEED: u64
pub struct ExportJob<'a> { pcm, input_path: Option<&Path>, output: &Path, settings: Settings, format: Format,
                           dither: Dither, tags: Option<Tags>, overwrite: bool }
pub struct Exported { frames: u64, path: PathBuf }
pub struct Tags { title, artist, album: Option<String>, track: Option<u32> }  Tags::{from_song(&SongInfo), with_suffix(speed, pitch)}
pub fn expand_name(template: &str, f: &NameFields) -> Result<String, RenderError>;  pub const DEFAULT_TEMPLATE: &str  // "{stem}-{speed}.{ext}"
pub struct NameFields { stem, ext, speed: Speed, pitch: Pitch, marker: Option<String>, loop_name: Option<String>, n: usize }
pub enum RenderError { Cancelled, EmptyRange, SourceStopped, Engine, UnknownFormat, Exists, SameAsInput, Template, Encode, Io }
```

## Invariants and contracts
- Output length is exactly `round(len / speed)` frames (`len` = range or song length); with `bypass` it is `len`. Start latency is never in the output (offline engine plus the limiter delay `latency_frames()` is dropped; the tail is flushed).
- Settings are fixed for the whole render (studied offline engines cannot swap or leave bypass). Speed/pitch are set on the chain BEFORE `study`.
- Blocks while the decode is still running (`Pcm::wait_ready`, no busy-spin); cancel is polled every 100 ms there and every 4096 output frames otherwise. Progress is called at the same rate.
- Deterministic: single-threaded FLAC encode, fixed-seed xorshift TPDF dither (+-1 LSB, 16 and 24 bit; none for 32f). Repeated exports are byte-identical.
- Range: 5 ms raised-cosine fade at both ends of the OUTPUT (range only; whole-song export has no fades).
- `export` writes `.<name>.part` next to the output and renames it; error or cancel removes it. `overwrite == false` refuses an existing file (checked before rendering and before rename). Output equal to `input_path` is refused always (paths canonicalised through their parent).
- Tags: WAV gets a `LIST/INFO` chunk (INAM/IART/IPRD/ITRK) appended after `data`; FLAC a VORBIS_COMMENT block. Title gets ` (75.0%, -2 st +15 c)` (typographic minus) unless speed and pitch are neutral.
- Channels: the file's channel count is kept (stereo stays stereo, mono stays mono).

## Gotchas
- The whole render is held in memory as f32 (5 min stereo at 70 % is about 165 MB).
- flacenc has no compression level: default settings, block 4096 (SPEC-EXP-010 AC2 "level 5" is not met exactly). flacenc writes the last short block as STREAMINFO min block size, which Symphonia rejects; `flac.rs` patches min = max.
- RubberBand prints "Cannot set time ratio while studying" on stderr during an offline render (the chain re-sends speed/pitch to the engine); harmless. Follow-up in dsp.
- No resampling (SPEC-EXP-010 AC4), no fade-in/out, no loop export yet.
- `{ext}` in name templates is the OUTPUT extension. `{speed}` is `75` or `72.5`.

## Typical use
```rust
let pcm = slowdown_decode::open(path)?.decode(|_| {})?;
let job = ExportJob { pcm: &pcm, input_path: Some(path), output: out, settings, format: Format::from_path(out)?,
                      dither: Dither::Tpdf, tags: Some(Tags::from_song(&info)), overwrite: false };
let cancel = AtomicBool::new(false);
export(&job, &cancel, &mut |p| eprintln!("{:.0}%", p.fraction() * 100.0))?;
```
