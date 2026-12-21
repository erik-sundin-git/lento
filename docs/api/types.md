# lento-types
Plain shared data types and the parsers every front end uses (CLI, GUI, IPC). No I/O. Package `lento-types`.

## Summary
Plain shared data types and the parsers every front end uses (CLI, GUI, IPC). No I/O.
- `Speed` (percent of original, 20..=200, 0.1% steps; `ratio()`), `Pitch` (total cents, +-1250; `from_parts`), `Quality { Best, Fast }` (`engine()` maps to a stretch engine).
- `Time` (seconds of the original song), `SamplePos` (frame index), `TimeRef::parse` + `resolve(&TimeContext)` for "1:23.4", "end-2", "@verse +2", "@3".
- `LoopRegion::new(p, q, duration)` (A < B, 50 ms minimum), `Marker`, `TempoGrid` (bpm 20..=300, snap, nudge), `SnapUnit`, `tap_tempo`.
- `StemLevel { gain_db: f32, mute, solo }` (M5-07): one stem's mixer setting, `Default` neutral; shared by engine and render.
- Nested stems (M7-03, ADR 0011): `stem_parent(name)` (`vocals/lead` → `Some("vocals")`), `stem_parents(&names) -> Vec<Option<usize>>` (parent index among the loaded names), `resolve_nested(&levels, &parents) -> Vec<StemLevel>` (a parent with loaded children is silent; its gain/mute/solo carry to the children). All allocate: off the real-time threads.
- `Speed::parse`, `Pitch::parse`, `validate_name`; errors are `ParseError`, `ResolveError`.
- Out-of-range input is clamped, not an error: constructors and parsers return `Clamped<T> { value, warning }`. Show the warning (SPEC-CLI-003 AC2). `Err` only for unparseable text.
- Parsers use integer math, so equal decimals give equal results; no exponent, inf or nan.
- Times are always seconds of the original song, never of stretched output; `SamplePos` counts frames, not interleaved samples.
- Marker and loop names must be non-empty, not all digits, and must not end in an offset like `-2`.
- `StretchEngineKind::R2Mixed` exists but is not user-selectable.
- Depends on: nothing from the workspace (not on dsp). Used by: every other crate.

## Public API (all re-exported at the crate root)
```rust
pub struct Clamped<T> { pub value: T, pub warning: Option<RangeWarning> }   // Clamped::ok(value)
pub struct RangeWarning { pub what: &'static str, pub requested: String, pub used: String } // Display
pub struct ParseError { pub what: &'static str, pub input: String, pub reason: &'static str } // thiserror

// Speed: percent of original, 20.0..=200.0 in 0.1% steps (stored as tenths)
Speed::{MIN, MAX, NORMAL}                       // Default == NORMAL
Speed::from_percent(percent: f64) -> Clamped<Speed>
Speed::from_ratio(ratio: f64) -> Clamped<Speed>
Speed::percent(self) -> f64;  Speed::ratio(self) -> f64
Speed::parse(input: &str) -> Result<Clamped<Speed>, ParseError>   // "75%", "0.75x", bare <5 = ratio else percent

// Pitch: total cents, -1250..=+1250
Pitch::{MAX_CENTS: i32, ZERO}                   // Default == ZERO
Pitch::from_cents(total: i32) -> Clamped<Pitch>
Pitch::from_parts(semitones: i32, cents: i32) -> Clamped<Pitch>
Pitch::total_cents(self) -> i32; semitones(self) -> i32; cents(self) -> i32; ratio(self) -> f64 // 2^(c/1200)
Pitch::parse(input: &str) -> Result<Clamped<Pitch>, ParseError>   // "-2st+15c", "+3st", "-35c", "-1.85", "−2 st +15 c"

// Time: seconds of ORIGINAL song (source time)
pub struct Time(f64);  Time::ZERO; Time::from_secs(f64); secs(self) -> f64   // Display, Default
Time::to_sample_pos(self, rate: u32) -> SamplePos       // nearest frame, ties up; negative/NaN -> 0
Time::display_with_duration(self, duration: Time) -> TimeDisplay   // h:mm:ss.fff if duration >= 1 h
pub struct SamplePos(pub u64);  SamplePos::to_time(self, rate: u32) -> Time   // frame index, not samples
pub enum TimeRef { Seconds(f64), Start(f64), End(f64), Name(String), Marker(usize, f64) }
TimeRef::parse(input: &str) -> Result<TimeRef, ParseError>   // "83.5", "1:23.450", "start", "end-2", "@verse +2", "@3"
TimeRef::resolve(&self, ctx: &impl TimeContext) -> Result<Clamped<Time>, ResolveError>  // clamps to [0, duration]
pub trait TimeContext { fn duration(&self) -> Time; fn named(&self, name: &str) -> Option<Time>; fn marker(&self, number: usize) -> Option<Time>; }
pub enum ResolveError { UnknownName(String), NoMarker(usize) }
pub fn validate_name(name: &str) -> Result<(), ParseError>

// Loops and markers (times are source seconds; 50 ms minimum loop)
LoopRegion::new(p: Time, q: Time, duration: Time) -> Clamped<LoopRegion>  // swaps so A<B, clamps, extends at B (else A moves at song end)
LoopRegion::{a(), b(), len_secs(), set_a(t, dur), set_b(t, dur)}           // set_* swap if crossing
LoopRegion::{nudge_a(delta), nudge_b(delta, dur), nudge_whole(delta, dur)} -> LoopRegion  // stop at limits; whole keeps length
pub struct Marker { pub time: Time, pub label: String, pub color: Option<u32> };  Marker::new(time, number) // "Marker N"
// Tempo grid: beat k at downbeat + k*60/bpm
TempoGrid::new(bpm, downbeat, beats_per_bar: u8) -> Clamped<TempoGrid>     // bpm 20..=300 (0.01), bars 1..=16; pub downbeat
TempoGrid::{bpm, beats_per_bar, beat_len, beat_time(i64), beat_at(Time)->f64, snap(Time, SnapUnit), loop_from(a, n, SnapUnit, dur) (warns if n not in 1..=64), halved, doubled}
TempoGrid::snap_loop(p, q, unit, dur) -> Clamped<LoopRegion>  // whole units, >= 1 unit; A moves back at song end; warns only if song < 1 unit
TempoGrid::{nudge_a_units(r, n, unit), nudge_b_units(r, n, unit, dur), nudge_loop_units(r, n, unit, dur)} -> LoopRegion  // stop at 0 / song end / 1 unit between A and B
pub enum SnapUnit { Beat /*default*/, Bar }
tap_tempo(taps: &[f64], speed: Speed) -> Option<f64>   // >=4 taps in last series (gap >2 s resets), median interval, x100/speed; result NOT clamped to 20..=300 (TempoGrid::new clamps)

pub enum Quality { Best /*default*/, Fast }   Quality::ALL: [Quality; 2]; name(self) -> &'static str ("best"/"fast")
Quality::engine(self) -> StretchEngineKind     // Best->R3Finer, Fast->R3Short (only place the mapping lives, ADR 0001)
pub enum StretchEngineKind { R3Finer, R3Short, R2Mixed }   // mirrors lento_dsp RubberBandEngine 1:1
```

## Invariants
- Out-of-range input is clamped, not an error: check `Clamped::warning` and show it (SPEC-CLI-003 AC2). `Err(ParseError)` only for unparseable text.
- Parsers use integer math so equal decimals give equal results; no exponent/inf/nan accepted.
- Times are always seconds of the original song, never of stretched output.
- `SamplePos` counts frames (not interleaved samples).

## Gotchas
- `validate_name`: a marker/loop name must be non-empty, no surrounding spaces, not all digits (`@3` is marker 3), and not end in an offset like `-2` / `+0.5`.
- `TimeRef::Name` resolution tries the whole text as a name first, then splits a trailing offset.
- `StretchEngineKind::R2Mixed` is not user-selectable (owner decision 2026-11-09); `Quality` has no variant for it.
- `types` does not depend on `dsp`; the dsp enum mapping is done on the dsp side.

## Typical use
```rust
let s = Speed::parse("70%").unwrap();          // Clamped<Speed>
if let Some(w) = &s.warning { eprintln!("{w}"); }
let ratio = s.value.ratio();                    // 0.7
let p = Pitch::parse("-2st+15c").unwrap().value;
let engine = Quality::Fast.engine();            // StretchEngineKind::R3Short
let frame = TimeRef::parse("@verse +2")?.resolve(&ctx)?.value.to_sample_pos(48_000);
```
