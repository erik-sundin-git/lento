// SPDX-License-Identifier: GPL-3.0-or-later
//! The DSP step and the output callback, driven on the test thread: no allocation,
//! and the playhead stamp through a seek.
#![allow(clippy::unwrap_used)]
use std::sync::Arc;

use lento_audio_out::Timing;
use lento_decode::Pcm;
use lento_types::{Quality, Speed};

use super::rt::{self, Shared, ToDsp, Trash};
use super::worker::{self, Key};
use super::{DEFAULT_BUFFER_FRAMES, Ordering, Params, position};

pub(super) const RATE: u32 = 48_000;
pub(super) const MS: u64 = 1_000_000;
/// The null backend's latency and the period it runs at for our 1024-frame buffers.
pub(super) const LATENCY_MS: f64 = 20.0;
pub(super) const PERIOD_NS: u64 = DEFAULT_BUFFER_FRAMES as u64 * 1_000_000_000 / RATE as u64;
/// The chain's limiter look-ahead (4 ms).
pub(super) const LOOKAHEAD_MS: f64 = 4.0;

/// The 10 s, 48 kHz stereo reference song, fully decoded.
pub(super) fn song() -> Option<Pcm> {
    let path = lento_testkit::fixture("ref")?;
    Some(lento_decode::open(&path).unwrap().decode(|_| {}).unwrap())
}

pub(super) fn key(quality: Quality) -> Key {
    Key {
        rate: RATE,
        channels: 2,
        quality,
    }
}

pub(super) fn params(percent: f64) -> Params {
    Params {
        speed: Speed::from_percent(percent).value,
        ..Params::default()
    }
}

/// Loop settings with this region (looping on while `Some`) and crossfade.
pub(super) fn looped(region: Option<lento_types::LoopRegion>, ms: f64) -> crate::LoopSettings {
    crate::LoopSettings {
        region,
        enabled: region.is_some(),
        crossfade_ms: ms,
        ..crate::LoopSettings::default()
    }
}

// ---- The real-time parts, driven on the test thread ----

/// The DSP step and the callback, without their threads.
pub(super) struct Pipes {
    pub(super) p: rt::Pipes,
    pub(super) shared: Arc<Shared>,
    pub(super) buf: Vec<f32>,
    now: u64,
}

impl Pipes {
    pub(super) fn new(p: &Params) -> Self {
        let shared = Arc::new(Shared::new(p));
        let pipes = rt::pipes(&shared, 2, 2, RATE, 2400);
        Self {
            p: pipes,
            shared,
            buf: vec![0.0; 2 * DEFAULT_BUFFER_FRAMES as usize],
            now: 0,
        }
    }

    /// Send a new chain at `at` seconds (a seek), as the control thread does.
    pub(super) fn seek(&mut self, live: Box<rt::Live>) {
        let g = live.generation;
        assert!(self.p.to_dsp.push(ToDsp::Chain(live)).is_ok());
        self.shared.flush.store(g, Ordering::Release);
    }

    /// Fill the ring, then run one callback. `rt-critical` parts only.
    pub(super) fn callback(&mut self) {
        while self.p.dsp.step() {}
        self.render();
    }

    /// One callback, without filling the ring first.
    fn render(&mut self) {
        let t = Timing {
            frames_before: 0,
            callback_ns: self.now,
            playback_ns: self.now + (LATENCY_MS * 1e6) as u64,
        };
        self.p.render.render(&mut self.buf, &t);
        self.now += PERIOD_NS;
    }

    pub(super) fn stamp(&self) -> position::Stamp {
        self.shared.stamp.load(16).unwrap()
    }
}

/// A ring that runs dry while audio plays is counted (tests assert there is none).
#[test]
fn a_dry_ring_counts_an_underrun() {
    let Some(pcm) = song() else { return };
    let p = params(100.0);
    let mut t = Pipes::new(&p);
    let st = worker::build(key(Quality::Best)).unwrap();
    t.seek(rt::live(&pcm, 0.0, st, &p, 1));
    t.shared.playing.store(true, Ordering::Release);
    for _ in 0..4 {
        t.callback();
    }
    let underruns = |t: &Pipes| t.shared.underruns.load(Ordering::Relaxed);
    assert_eq!(underruns(&t), 0);
    // The ring holds 2560 frames; without the DSP step, the second callback runs dry.
    t.render();
    assert_eq!(underruns(&t), 0);
    t.render();
    assert_eq!(underruns(&t), 1);
}

/// After a seek, a new chain with too little queued to fill the callback is held back
/// (silent, gain 0): that is counted as an underrun too.
#[test]
fn a_held_back_chain_counts_an_underrun() {
    let Some(pcm) = song() else { return };
    let p = params(100.0);
    let mut t = Pipes::new(&p);
    let st = worker::build(key(Quality::Best)).unwrap();
    t.seek(rt::live(&pcm, 0.0, st, &p, 1));
    t.shared.playing.store(true, Ordering::Release);
    for _ in 0..4 {
        t.callback();
    }
    let st = worker::build(key(Quality::Best)).unwrap();
    t.seek(rt::live(&pcm, 5.0, st, &p, 2));
    // One block of the new chain only: the callback fades the old audio out, drops it,
    // and cannot fill the remaining 784 frames with the new one.
    assert!(t.p.dsp.step());
    t.render();
    assert_eq!(t.shared.underruns.load(Ordering::Relaxed), 1);
    // Once the DSP thread has caught up, the new chain plays (heard a latency later).
    for _ in 0..3 {
        t.callback();
    }
    assert_eq!(t.stamp().generation, 2);
    assert_eq!(t.shared.underruns.load(Ordering::Relaxed), 1);
}

/// Neither the DSP step nor the callback allocates or frees, through play, a seek, a
/// quality swap, speed and pitch changes, pause and resume, and the song's end. Also
/// measures how long a swap takes to prime and crossfade (dsp follow-up).
#[test]
fn dsp_step_and_callback_do_not_allocate() {
    let Some(pcm) = song() else { return };
    let p = params(70.0);
    let mut t = Pipes::new(&p);
    let first = rt::live(&pcm, 0.0, worker::build(key(Quality::Best)).unwrap(), &p, 1);
    let seek = rt::live(&pcm, 5.0, worker::build(key(Quality::Best)).unwrap(), &p, 2);
    let fast = worker::build(key(Quality::Fast)).unwrap();
    let end = rt::live(&pcm, 9.8, worker::build(key(Quality::Best)).unwrap(), &p, 3);
    t.shared.playing.store(true, Ordering::Release);
    t.seek(first);
    // Settle the first blocks outside the count (nothing should allocate here either).
    for _ in 0..4 {
        t.callback();
    }
    let (mut seek, mut fast, mut end) = (Some(seek), Some(fast), Some(end));
    let mut swap_at = None;
    let mut primed = None;
    let (_, allocs) = lento_testkit::rt::count_allocs(|| {
        for i in 0..400 {
            match i {
                20 => t.seek(seek.take().unwrap()),
                60 => {
                    let _ = t.p.to_dsp.push(ToDsp::Swap(fast.take().unwrap()));
                    swap_at = Some(t.p.trash.slots());
                }
                150 => t.shared.set_params(&Params {
                    pitch: lento_types::Pitch::from_cents(-215).value,
                    ..params(120.0)
                }),
                180 => t.shared.set_params(&Params {
                    volume_db: -6.0,
                    bypass: true,
                    ..params(120.0)
                }),
                200 => t.shared.playing.store(false, Ordering::Release),
                230 => t.shared.playing.store(true, Ordering::Release),
                300 => t.seek(end.take().unwrap()),
                _ => {}
            }
            t.callback();
            // The swapped-out stretcher is retired once the crossfade has ended.
            if let (Some(n), None) = (swap_at, primed)
                && t.p.trash.slots() > n
            {
                primed = Some(i - 60);
            }
        }
    });
    assert_eq!(allocs, 0);
    assert!(t.stamp().ended, "the end was heard");
    let callbacks = primed.expect("the swap completed");
    let ms = callbacks as f64 * PERIOD_NS as f64 / 1e6;
    eprintln!("quality swap: old stretcher retired {ms:.0} ms (± one callback) after the swap");
    assert!(ms < 500.0, "{ms} ms");
    // Everything replaced came back to be dropped off the real-time threads.
    let mut back = (0, 0);
    while let Ok(x) = t.p.trash.pop() {
        match x {
            Trash::Chain(_) => back.0 += 1,
            Trash::Stretcher(_) => back.1 += 1,
            Trash::Cue(_) => {}
        }
    }
    assert_eq!(back, (2, 1));
}

/// The stamp is the source frame at the DAC: one output latency and the limiter's
/// look-ahead behind what the callback writes. After a seek it switches to the new
/// generation once the new audio is heard.
#[test]
fn stamp_follows_the_heard_frame_through_a_seek() {
    let Some(pcm) = song() else { return };
    let p = params(100.0);
    let mut t = Pipes::new(&p);
    t.shared.playing.store(true, Ordering::Release);
    t.seek(rt::live(
        &pcm,
        0.0,
        worker::build(key(Quality::Best)).unwrap(),
        &p,
        1,
    ));
    let lag = (LATENCY_MS + LOOKAHEAD_MS) * 48.0;
    for k in 0..20u64 {
        t.callback();
        let heard = (k * u64::from(DEFAULT_BUFFER_FRAMES)) as f64 - lag;
        let s = t.stamp();
        if heard > 0.0 {
            assert!(
                (s.source_frame - heard).abs() < 1.0,
                "{k}: {s:?} vs {heard}"
            );
            assert_eq!((s.step, s.generation), (1.0, 1));
        }
    }
    t.seek(rt::live(
        &pcm,
        5.0,
        worker::build(key(Quality::Best)).unwrap(),
        &p,
        2,
    ));
    // The callback that sees the seek fades the old audio out (5 ms = 240 frames), drops
    // the rest, and goes on with the new chain the DSP step has queued behind it (enough
    // to fill the callback: M1-14).
    t.callback();
    let new_from = 20 * u64::from(DEFAULT_BUFFER_FRAMES) + 240;
    let latency = LATENCY_MS * 48.0;
    let lookahead = LOOKAHEAD_MS * 48.0;
    for k in 21..30u64 {
        t.callback();
        // The output frame at the DAC, and the source frame in it.
        let at_dac = (k * u64::from(DEFAULT_BUFFER_FRAMES)) as f64 - latency;
        let s = t.stamp();
        if at_dac >= new_from as f64 {
            let want = 240_000.0 + (at_dac - new_from as f64 - lookahead).max(0.0);
            assert!((s.source_frame - want).abs() < 1.0, "{k}: {s:?} vs {want}");
            assert_eq!(s.generation, 2);
        } else {
            assert_eq!(s.generation, 1, "{k}: old audio still heard");
        }
    }
}

/// Marks carry the song's channel layout to the output's: mono plays on both channels.
#[test]
fn mono_is_mapped_to_both_output_channels() {
    let (mut tx, mut rx) = rtrb::RingBuffer::<f32>::new(64);
    let block: Vec<f32> = (0..rt::BLOCK).map(|i| i as f32).collect();
    rt::write_ring(&mut tx, &block, 2, 3);
    let got: Vec<f32> = std::iter::from_fn(|| rx.pop().ok()).collect();
    assert_eq!(got, [0.0, 0.0, 1.0, 1.0, 2.0, 2.0]);
}

/// No allocation either while the source is not decoded yet (`CursorSource` returns
/// `NotReady`; the playhead holds), or for a swap that arrives with no chain playing.
#[cfg(unix)]
#[test]
fn no_alloc_while_waiting_for_the_decoder_or_without_a_chain() {
    use std::io::Write;
    use std::time::{Duration, Instant};
    let Some(path) = lento_testkit::fixture("wav16") else {
        return;
    };
    let bytes = std::fs::read(&path).unwrap();
    let name = format!("lento-engine-rt-{}.fifo", std::process::id());
    let fifo = std::env::temp_dir().join(name);
    let _ = std::fs::remove_file(&fifo);
    let made = std::process::Command::new("mkfifo").arg(&fifo).status();
    assert!(made.unwrap().success(), "mkfifo");
    let (go_tx, go_rx) = crossbeam_channel::bounded::<()>(0);
    let writer = {
        let fifo = fifo.clone();
        std::thread::spawn(move || {
            let mut w = std::fs::OpenOptions::new().write(true).open(&fifo).unwrap();
            // About 1.5 s of audio, then the decoder waits.
            let _ = w.write_all(&bytes[..300 * 1024]);
            let _ = go_rx.recv();
        })
    };
    let job = lento_decode::open(&fifo).unwrap().spawn(|_| {});
    let pcm = job.pcm().clone();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut seen = 0;
    while pcm.frames_ready() < 65_536 || seen != pcm.frames_ready() {
        seen = pcm.frames_ready();
        assert!(Instant::now() < deadline, "decode never got going");
        std::thread::sleep(Duration::from_millis(50));
    }
    let ready = pcm.frames_ready() as f64;
    let p = params(100.0);
    let mut t = Pipes::new(&p);
    t.shared.playing.store(true, Ordering::Release);
    t.seek(rt::live(
        &pcm,
        0.0,
        worker::build(key(Quality::Best)).unwrap(),
        &p,
        1,
    ));
    for _ in 0..4 {
        t.callback();
    }
    let mut idle = Pipes::new(&p);
    let mut spare = Some(worker::build(key(Quality::Fast)).unwrap());
    let (_, allocs) = lento_testkit::rt::count_allocs(|| {
        for i in 0..150 {
            if i == 10 {
                let _ = idle.p.to_dsp.push(ToDsp::Swap(spare.take().unwrap()));
            }
            t.callback();
            idle.callback();
        }
    });
    assert_eq!(allocs, 0);
    // 3 s played of 1.5 s decoded: the playhead holds where the decoded audio ends.
    let s = t.stamp();
    assert_eq!(s.step, 0.0, "{s:?}");
    assert!(s.source_frame <= ready + 1.0, "{s:?} vs {ready}");
    assert!(matches!(idle.p.trash.pop(), Ok(Trash::Stretcher(_))));
    drop(go_tx);
    writer.join().unwrap();
    drop(job);
    let _ = std::fs::remove_file(&fifo);
}

/// Rule 3: looping does not allocate on the DSP step or in the callback: loop set, wraps
/// (0.1 s passes), a B moved behind the playhead, the crossfade changed, the loop cleared.
#[test]
fn loop_commands_and_wraps_do_not_allocate() {
    let Some(pcm) = song() else { return };
    let p = params(70.0);
    let mut t = Pipes::new(&p);
    t.seek(rt::live(
        &pcm,
        0.9,
        worker::build(key(Quality::Best)).unwrap(),
        &p,
        1,
    ));
    t.shared.playing.store(true, Ordering::Release);
    let s = lento_types::Time::from_secs;
    let lp = |b| Some(lento_types::LoopRegion::new(s(1.0), s(b), s(10.0)).value);
    for _ in 0..4 {
        t.callback();
    }
    let (_, allocs) = lento_testkit::rt::count_allocs(|| {
        for i in 0..200 {
            let m = match i {
                0 => Some(ToDsp::Loop(looped(lp(1.1), 10.0))),
                100 => Some(ToDsp::Loop(looped(lp(1.05), 5.0))),
                150 => Some(ToDsp::Loop(looped(None, 10.0))),
                _ => None,
            };
            if let Some(m) = m {
                assert!(t.p.to_dsp.push(m).is_ok());
            }
            t.callback();
        }
    });
    assert_eq!(allocs, 0);
    let st = t.stamp();
    assert!(st.wraps > 20, "{} wraps", st.wraps);
    assert!(
        st.source_frame > 1.1 * f64::from(RATE),
        "plays on after the loop is cleared"
    );
}

/// M1-14/15 follow-up (`SPEC-PLAY-020` AC3): one oversized callback raises the queued
/// target for at most a second, then it falls back to the granted period; steady large
/// callbacks keep it raised and never run dry.
#[test]
fn an_oversized_callback_raises_the_period_only_for_a_while() {
    let Some(pcm) = song() else { return };
    let p = params(100.0);
    let mut t = Pipes::new(&p);
    t.shared.granted.store(1024, Ordering::Relaxed);
    t.seek(rt::live(
        &pcm,
        0.0,
        worker::build(key(Quality::Best)).unwrap(),
        &p,
        1,
    ));
    let mut big = vec![0.0; 2 * 8192];
    let timing = Timing {
        frames_before: 0,
        callback_ns: 0,
        playback_ns: 0,
    };
    t.p.render.render(&mut big, &timing);
    let period = |t: &Pipes| t.shared.period.load(Ordering::Relaxed);
    assert_eq!(period(&t), 8192);
    // While the host keeps asking for 8192 frames, the ring keeps two of them queued.
    t.shared.playing.store(true, Ordering::Release);
    for _ in 0..10 {
        while t.p.dsp.step() {}
        t.p.render.render(&mut big, &timing);
    }
    assert_eq!(t.shared.underruns.load(Ordering::Relaxed), 0);
    assert_eq!(period(&t), 8192);
    for _ in 0..47 {
        t.callback();
    }
    assert_eq!(period(&t), 1024, "back to the granted period after ~1 s");
}

/// The 240 BPM click track (clicks 0.25 s apart, half a beat in), 1.5 s, decoded once
/// (tests run in parallel and would share the temporary file).
fn click_song() -> Pcm {
    static SONG: std::sync::OnceLock<Pcm> = std::sync::OnceLock::new();
    SONG.get_or_init(write_click_song).clone()
}

fn write_click_song() -> Pcm {
    let x = lento_testkit::seam::bpm_click_track(RATE, 1.5, 240.0, 0, 0.8);
    let name = format!("lento-trainer-{}.wav", std::process::id());
    let path = std::env::temp_dir().join(name);
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: RATE,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(&path, spec).unwrap();
    x.iter()
        .for_each(|&v| (0..2).for_each(|_| w.write_sample(v).unwrap()));
    w.finalize().unwrap();
    let pcm = lento_decode::open(&path).unwrap().decode(|_| {}).unwrap();
    let _ = std::fs::remove_file(&path);
    pcm
}

/// `SPEC-TRAIN-001` AC3–AC5 with `SPEC-LOOP-031` AC4: the click track looped over the two
/// beats [0.5, 1.0) (clicks at 0.625 and 0.875 s), the trainer going `from` → `to` (%)
/// by `step` points every pass, for `passes` passes from A. Asserts the speed of each
/// pass is `want` (then the target), and the beat intervals (click peaks): inside pass k
/// one beat at its speed, across wrap k + 1 half a beat at each side's speed. A wrap
/// interval between speeds within 100–150 % is within ±2 ms (`SPEC-LOOP-031` AC4); any
/// other within the largest in-pass error (R3's placement jitter) + 2 ms: R3 scatters
/// click peaks up to ±2 ms at 160–200 % (±1.5 ms at a steady 200 %) and places them a
/// speed-dependent distance from the ideal below 100 % (`stepped.rs`), which a step
/// shows once. The clicks' drift from the start stays within 2 × that jitter + 4 ms: a
/// step on the wrong pass or past the target moves every later click by ≥ 11 ms for
/// 5-point steps; the bound is capped at 8 ms. A step one block (512 frames) off moves
/// the wrap interval by 5 ms at 50 → 65 %; the cap keeps that visible in the 50-wrap
/// test. Rule 3: the steps (scheduled, split, applied) do not allocate.
fn trainer_clicks(pcm: &Pcm, (from, to, step): (f64, f64, f64), passes: usize, want: &[f64]) {
    trainer_clicks_at(pcm, (from, to, step), passes, want, 0, 0.0);
}

/// [`trainer_clicks`] with the pitch shifted by `cents` and a gap of `gap` s (output
/// time) between passes.
fn trainer_clicks_at(
    pcm: &Pcm,
    (from, to, step): (f64, f64, f64),
    passes: usize,
    want: &[f64],
    cents: i32,
    gap: f64,
) {
    let settings = {
        let pct = |v: f64| Speed::from_percent(v).value;
        crate::TrainerSettings::new(pct(from), pct(to), step, 1)
    };
    let speeds: Vec<f64> = (0..=passes as u32)
        .map(|k| settings.speed_after(k).ratio())
        .collect();
    let target = to / 100.0;
    for (k, &s) in speeds.iter().enumerate() {
        let w = want.get(k).map_or(target, |w| w / 100.0);
        assert!((s - w).abs() < 1e-9, "pass {k}: {s} not {w}");
    }
    let p = Params {
        pitch: lento_types::Pitch::from_cents(cents).value,
        ..params(from)
    };
    let mut t = Pipes::new(&p);
    let mut live = rt::live(pcm, 0.5, worker::build(key(Quality::Best)).unwrap(), &p, 1);
    let s = lento_types::Time::from_secs;
    let region = lento_types::LoopRegion::new(s(0.5), s(1.0), s(1.5)).value;
    let with_gap = crate::LoopSettings {
        gap: Some(lento_dsp::GapLen::Seconds(gap)),
        ..looped(Some(region), 10.0)
    };
    rt::apply_loop(&mut live.chain, &with_gap);
    let (base, id, wraps) = (0, 1, 0);
    live.trainer = Some(rt::Run {
        settings,
        base,
        id,
        wraps,
    });
    t.shared.trainer.store(1, Ordering::Release);
    t.seek(live);
    t.shared.playing.store(true, Ordering::Release);
    let secs: f64 = speeds.iter().map(|s| 0.5 / s + gap).sum::<f64>() + 0.3;
    let calls = (secs * f64::from(RATE) / f64::from(DEFAULT_BUFFER_FRAMES)) as usize;
    let mut out = Vec::with_capacity((calls + 1) * DEFAULT_BUFFER_FRAMES as usize);
    let (_, allocs) = lento_testkit::rt::count_allocs(|| {
        for _ in 0..calls {
            t.callback();
            out.extend(t.buf.iter().step_by(2));
        }
    });
    assert_eq!(allocs, 0);
    assert_eq!(t.shared.underruns.load(Ordering::Relaxed), 0);
    let on = click_times(&out);
    assert!(on.len() > 2 * passes, "{on:?} from {from}");
    let want = |i: usize| match (speeds[i / 2], speeds[i / 2 + 1]) {
        (s, _) if i.is_multiple_of(2) => 0.25 / s,
        (s, n) => 0.125 / s + 0.125 / n + gap,
    };
    let signed: Vec<f64> = (0..2 * passes)
        .map(|i| on[i + 1] - on[i] - want(i))
        .collect();
    let ms: Vec<String> = signed.iter().map(|e| format!("{:+.1}", e * 1e3)).collect();
    let jitter = signed
        .iter()
        .step_by(2)
        .fold(0.0, |a: f64, &e| a.max(e.abs()));
    let mut drift = 0.0;
    for (i, e) in signed.iter().enumerate() {
        drift += e;
        let in_spec = |s: f64| (1.0..=1.5).contains(&s);
        let fixed = in_spec(speeds[i / 2]) && in_spec(speeds[i / 2 + 1]);
        let bound = if fixed { 0.0 } else { jitter } + 0.002;
        let drift_bound = (2.0 * jitter + 0.004).min(0.008);
        let bad = (i % 2 == 1 && e.abs() > bound) || drift.abs() > drift_bound;
        assert!(!bad, "interval {i} from {from}: errors (ms) {ms:?}");
    }
}

/// The clicks' peaks in seconds: each onset the detector finds, refined to the largest
/// sample within the next 40 ms. The detector itself fires at the start of R3's
/// transient smear, up to 16 ms before the peak at 50 % and ±3 ms from click to click;
/// the peaks scatter ≤ 1.5 ms inside a pass.
fn click_times(out: &[f32]) -> Vec<f64> {
    lento_testkit::onset::onsets(out, RATE)
        .into_iter()
        .map(|t| {
            let a = (t * f64::from(RATE)) as usize;
            let b = (a + 1920).min(out.len());
            let peak = (a..b).fold(a, |p, i| if out[i].abs() > out[p].abs() { i } else { p });
            peak as f64 / f64::from(RATE)
        })
        .collect()
}

/// Up (slow, the default 5-point step) and down (fast): each step lands on its wrap,
/// never past the target, and it keeps looping at the target. Below 100 % the wrap adds
/// ≤ 2 ms to R3's in-pass jitter (≤ 1.3 ms at 50 %). Not tested, documented: a 15-point
/// step 50 → 65 % measures +3.2 ms, of which ≈ 2.7 ms is R3 placing clicks 130 frames
/// later at 65 % than at 50 % (`stepped.rs`), not the wrap.
#[test]
fn trainer_steps_land_on_the_wraps_without_allocating() {
    let pcm = click_song();
    trainer_clicks(&pcm, (50.0, 60.0, 5.0), 4, &[50.0, 55.0, 60.0]);
    trainer_clicks(&pcm, (200.0, 150.0, 20.0), 5, &[200.0, 180.0, 160.0, 150.0]);
}

/// The same with the pitch up 5 semitones: the split uses the input window, which does
/// not change with pitch (R3's pad is 2048 frames at 0 and +5 st; its start delay, 1535
/// at +5 st, is on the output side). 50 → 65 % +5 st was −7.2 ms (M2-07b: "one hop
/// early"), now +0.5 ms.
#[test]
fn trainer_steps_land_on_the_wraps_with_pitch() {
    let pcm = click_song();
    trainer_clicks_at(
        &pcm,
        (200.0, 150.0, 20.0),
        5,
        &[200.0, 180.0, 160.0, 150.0],
        500,
        0.0,
    );
    trainer_clicks_at(&pcm, (50.0, 65.0, 15.0), 3, &[50.0, 65.0], 500, 0.0);
}

/// `SPEC-LOOP-031` AC4 at 100 % and 150 %: steps from the dry lane (100 → 130 %: the
/// chain leaves dry ahead of the wrap, the engine's split fires at it; was +13.7 ms),
/// to it (120 → 100 %) and between stretched speeds (150 → 120 %), each within ±2 ms
/// (measured +0.3, −1.1 and −0.4 ms; the old split gave +13.7, +2.7 and +3.2 ms).
#[test]
fn trainer_steps_from_and_to_100_percent_are_in_time() {
    let pcm = click_song();
    trainer_clicks(&pcm, (100.0, 130.0, 30.0), 3, &[100.0, 130.0]);
    trainer_clicks(&pcm, (120.0, 100.0, 20.0), 3, &[120.0, 100.0]);
    trainer_clicks(&pcm, (150.0, 120.0, 30.0), 3, &[150.0, 120.0]);
}

/// The same over 50 wraps, the trainer stepping at every one (150 → 200 % in 1-point
/// steps): every wrap interval within the fixed ±2 ms. (The 100-wrap spec length took
/// 10 s; 50 wraps cover the same speed range and the same per-wrap rule.)
#[test]
fn trainer_steps_land_on_50_wraps() {
    let pcm = click_song();
    let want: Vec<f64> = (0..=50).map(|k| 150.0 + f64::from(k)).collect();
    trainer_clicks(&pcm, (150.0, 200.0, 1.0), 51, &want);
}

/// Review fix (M2-07b3): at 100 % the chain is asked for the step's speed up to two pads
/// ahead of the wrap, the engine still at 1.0× until the split fires. A stop inside that
/// window drops the split and puts the chain back to 100 %: the engine, the chain and the
/// reported speed agree, and no step that was never rendered is kept. A loop clear in
/// the window takes the same path if the wrap is not read yet; here the reader is
/// already past B (it leads the playhead by more than the request does), so the wrap is
/// heard and its step rendered: either way the engine and the chain agree.
fn dropped_in_the_dry_lead(clear_loop: bool) {
    let pcm = click_song();
    let p = params(100.0);
    let mut t = Pipes::new(&p);
    let mut live = rt::live(&pcm, 0.5, worker::build(key(Quality::Best)).unwrap(), &p, 1);
    let s = lento_types::Time::from_secs;
    let region = lento_types::LoopRegion::new(s(0.5), s(1.0), s(1.5)).value;
    live.chain.source_mut().set_loop(Some(region), 10.0);
    let pct = |v: f64| Speed::from_percent(v).value;
    live.trainer = Some(rt::Run {
        settings: crate::TrainerSettings::new(pct(100.0), pct(130.0), 30.0, 1),
        base: 0,
        id: 1,
        wraps: 0,
    });
    t.shared.trainer.store(1, Ordering::Release);
    t.seek(live);
    t.shared.playing.store(true, Ordering::Release);
    let state = |t: &Pipes| {
        let l = t.p.dsp.live().unwrap();
        (
            l.chain.speed(),
            lento_dsp::stretch::Stretcher::speed(l.chain.stretcher()),
            l.chain.stretcher().pending(),
            l.early,
        )
    };
    // Into the window, one DSP block at a time (a callback renders 100 ms ahead, more
    // than the window): the chain asked for 130 %, the engine held at 1.0×.
    t.callback();
    let mut n = 0;
    while state(&t).0 != pct(130.0) {
        if !t.p.dsp.step() {
            t.render();
        }
        n += 1;
        assert!(n < 2000, "no early request before the wrap");
    }
    let (_, engine, _, early) = state(&t);
    assert_eq!((engine, early), (1.0, Some(pct(100.0))));
    if clear_loop {
        assert!(t.p.to_dsp.push(ToDsp::Loop(looped(None, 10.0))).is_ok());
    } else {
        t.shared
            .stop_speed
            .store(pct(100.0).tenths(), Ordering::Release);
        t.shared.trainer.store(0, Ordering::Release);
    }
    let (_, allocs) = lento_testkit::rt::count_allocs(|| {
        for _ in 0..40 {
            t.callback();
        }
    });
    assert_eq!(allocs, 0);
    let (chain, engine, pending, early) = state(&t);
    assert_eq!((chain.ratio(), pending, early), (engine, false, None));
    if clear_loop {
        assert!(chain == pct(100.0) || t.stamp().wraps == 1, "{chain:?}");
    } else {
        assert_eq!(chain, pct(100.0));
        assert_eq!(t.shared.held.load(Ordering::Acquire), 0, "no step kept");
    }
    assert_eq!(t.shared.underruns.load(Ordering::Relaxed), 0);
}

#[test]
fn stopping_the_trainer_in_the_dry_lead_keeps_100_percent() {
    dropped_in_the_dry_lead(false);
}

/// The loop cleared in the dry lead: the reader is already past B here, so the wrap is
/// heard and its step rendered; the engine and the chain agree either way.
#[test]
fn clearing_the_loop_in_the_dry_lead_keeps_chain_and_engine_agreed() {
    dropped_in_the_dry_lead(true);
}

/// A chain at 100 % (dry), looped over [0.5, 1.0) with the trainer on (100 → 130 %), and
/// played until the reader has read the first wrap (`read_wrap`) but the playhead is
/// still before it, or for one callback. Returns the pipes, the wrap's read frame and
/// the trainer's speed table.
fn dry_before_the_wrap(read_wrap: bool) -> (Pipes, u64, Vec<Speed>) {
    let pcm = click_song();
    let p = params(100.0);
    let mut t = Pipes::new(&p);
    let mut live = rt::live(&pcm, 0.5, worker::build(key(Quality::Best)).unwrap(), &p, 1);
    let s = lento_types::Time::from_secs;
    let region = lento_types::LoopRegion::new(s(0.5), s(1.0), s(1.5)).value;
    live.chain.source_mut().set_loop(Some(region), 10.0);
    t.seek(live);
    t.shared.playing.store(true, Ordering::Release);
    let mut n = 0;
    let read = |t: &mut Pipes| {
        let src = t.p.dsp.live_mut().map(|l| l.chain.source_mut());
        src.and_then(|s| s.wrap_read(1).filter(|_| s.wrapped() >= 1))
    };
    t.callback();
    while read_wrap && read(&mut t).is_none() {
        if !t.p.dsp.step() {
            t.render();
        }
        n += 1;
        assert!(n < 2000, "no wrap read");
    }
    let l = t.p.dsp.live_mut().unwrap();
    let w = l.chain.source_mut().wrap_read(1).unwrap();
    assert_eq!(l.chain.source_mut().wrapped(), u32::from(read_wrap));
    assert!(
        l.chain.source_position() < w as f64,
        "the playhead is before the wrap"
    );
    assert!(l.chain.plays_dry());
    let pct = |v: f64| Speed::from_percent(v).value;
    l.trainer = Some(rt::Run {
        settings: crate::TrainerSettings::new(pct(100.0), pct(130.0), 30.0, 1),
        base: 0,
        id: 1,
        wraps: 0,
    });
    t.shared.trainer.store(1, Ordering::Release);
    let speeds = (Speed::MIN.tenths()..=Speed::MAX.tenths())
        .map(|t| Speed::from_tenths(t).value)
        .collect();
    (t, w, speeds)
}

/// Review fix (M2-07b3): `drop_schedule` itself. The chain asked for 130 % ahead of the
/// wrap (`early` = 100 %), then the loop is cleared while the trainer runs: the next step
/// puts the chain back to 100 %, the engine stays at 1.0×, nothing is pending.
#[test]
fn clearing_the_loop_drops_an_early_request() {
    let (mut t, _, _) = dry_before_the_wrap(false);
    let pct = |v: f64| Speed::from_percent(v).value;
    let l = t.p.dsp.live_mut().unwrap();
    l.early = Some(pct(100.0));
    l.chain.set_speed(pct(130.0));
    assert!(t.p.to_dsp.push(ToDsp::Loop(looped(None, 10.0))).is_ok());
    // Room in the ring, so the step renders (and trains) at once.
    t.render();
    let (_, allocs) = lento_testkit::rt::count_allocs(|| {
        assert!(t.p.dsp.step());
    });
    assert_eq!(allocs, 0);
    let l = t.p.dsp.live().unwrap();
    let engine = lento_dsp::stretch::Stretcher::speed(l.chain.stretcher());
    assert_eq!(l.chain.speed(), pct(100.0));
    assert_eq!(
        (engine, l.early, l.chain.stretcher().pending()),
        (1.0, None, false)
    );
}

/// Review fix (M2-07b3): a chain still dry at the next `train` call after the early
/// request, with the reader already past B, waits for the playhead to reach the wrap
/// instead of using the wrap up through the fallback well before it.
#[test]
fn a_chain_still_dry_waits_for_the_wrap() {
    let (mut t, w, speeds) = dry_before_the_wrap(true);
    let pct = |v: f64| Speed::from_percent(v).value;
    let l = t.p.dsp.live_mut().unwrap();
    l.early = Some(pct(100.0));
    l.chain.set_speed(pct(130.0));
    assert!(l.chain.plays_dry());
    rt::train(l, true, &speeds);
    assert!(l.chain.source_position() < w as f64);
    assert_eq!(l.trainer.unwrap().wraps, 0, "the wrap is not used up early");
    assert_eq!(l.early, Some(pct(100.0)));
}

// ---- M2-07a2: pre-roll, gap and count-in on the live chain ----

/// The click track (240 BPM, clicks at 0.125 + 0.25 k s) looped over [0.5, 1.0) with
/// `l`'s extras and a grid of 240 BPM, started at the loop (`rt::start_loop`) at
/// `percent` and `quality`, for `secs` of output. At callback 20 the settings are sent
/// again (`ToDsp::Loop`). Rule 3: nothing allocates. Returns the left channel and the
/// stamp after every callback.
fn extras_run(
    l: crate::LoopSettings,
    percent: f64,
    quality: Quality,
    secs: f64,
) -> (Vec<f32>, Vec<position::Stamp>) {
    let pcm = click_song();
    let p = Params {
        quality,
        ..params(percent)
    };
    let mut t = Pipes::new(&p);
    let mut live = rt::live(&pcm, 0.5, worker::build(key(quality)).unwrap(), &p, 1);
    let s = lento_types::Time::from_secs;
    let region = lento_types::LoopRegion::new(s(0.5), s(1.0), s(1.5)).value;
    let grid = lento_types::TempoGrid::new(240.0, s(0.0), 4).value;
    let l = crate::LoopSettings {
        region: Some(region),
        enabled: true,
        grid: Some(grid),
        ..l
    };
    rt::apply_loop(&mut live.chain, &l);
    rt::start_loop(&mut live.chain, &l);
    t.seek(live);
    t.shared.playing.store(true, Ordering::Release);
    let calls = (secs * f64::from(RATE) / f64::from(DEFAULT_BUFFER_FRAMES)) as usize;
    let mut out = Vec::with_capacity((calls + 1) * DEFAULT_BUFFER_FRAMES as usize);
    let mut stamps = Vec::with_capacity(calls);
    let (_, allocs) = lento_testkit::rt::count_allocs(|| {
        for i in 0..calls {
            if i == 20 {
                assert!(t.p.to_dsp.push(ToDsp::Loop(l)).is_ok());
            }
            t.callback();
            out.extend(t.buf.iter().step_by(2));
            stamps.push(t.stamp());
        }
    });
    assert_eq!(allocs, 0);
    assert_eq!(t.shared.underruns.load(Ordering::Relaxed), 0);
    (out, stamps)
}

fn extras(pre_roll: f64, every: bool, gap: Option<lento_dsp::GapLen>) -> crate::LoopSettings {
    crate::LoopSettings {
        pre_roll,
        pre_roll_every_pass: every,
        gap,
        ..crate::LoopSettings::default()
    }
}

/// `SPEC-LOOP-010` AC2: the first pass starts at A − pre-roll; with "every pass" each
/// wrap goes there too, else to A.
#[test]
fn pre_roll_first_pass_and_every_pass() {
    let a = 0.5 * f64::from(RATE);
    let pre = 0.25 * f64::from(RATE);
    for every in [false, true] {
        let (_, stamps) = extras_run(extras(0.25, every, None), 100.0, Quality::Best, 2.5);
        let first = |w: u32| {
            stamps
                .iter()
                .filter(|s| s.generation == 1 && s.step > 0.0 && s.wraps == w)
                .map(|s| s.source_frame)
                .fold(f64::INFINITY, f64::min)
        };
        let start = first(0);
        assert!(
            (a - pre..a - pre + 2048.0).contains(&start),
            "{every}: {start}"
        );
        assert!(stamps.last().unwrap().wraps >= 2);
        let after = first(1).min(first(2));
        if every {
            assert!(after < a - pre + 2048.0, "every pass: {after}");
        } else {
            assert!(after >= a - 480.0, "first pass only: {after}");
        }
    }
}

/// `SPEC-LOOP-011` AC3, `SPEC-LOOP-032` AC1: a gap in seconds (output time) and in beats
/// of the grid (`n × 60 / BPM / speed`) lengthens the interval across each wrap by the
/// gap, ±2 ms (click peaks); inside a pass it is one beat. The reported position never
/// jumps during the gap: it holds, then goes on (and goes back only at a wrap).
#[test]
fn a_gap_lengthens_each_pass_by_its_output_time() {
    use lento_dsp::GapLen;
    for (percent, gap, gap_secs) in [
        (100.0, GapLen::Seconds(0.3), 0.3),
        (150.0, GapLen::Seconds(0.3), 0.3),
        (100.0, GapLen::Beats(2.0), 0.5),
        (150.0, GapLen::Beats(2.0), 0.5 / 1.5),
    ] {
        let speed = percent / 100.0;
        let pass = 0.5 / speed + gap_secs;
        let l = extras(0.0, false, Some(gap));
        let (out, stamps) = extras_run(l, percent, Quality::Best, 3.3 * pass + 0.3);
        let on = click_times(&out);
        assert!(on.len() >= 6, "{gap:?} at {percent}: {on:?}");
        let beat = 0.25 / speed;
        for (i, w) in on.windows(2).enumerate() {
            let d = w[1] - w[0];
            let want = if d > 1.5 * beat {
                beat + gap_secs
            } else {
                beat
            };
            let e = (d - want) * 1e3;
            assert!(
                e.abs() <= 2.0,
                "{gap:?} at {percent}: interval {i} {e:+.2} ms"
            );
        }
        let per_call = f64::from(DEFAULT_BUFFER_FRAMES) * speed;
        let sound = stamps
            .iter()
            .position(|s| s.generation == 1 && s.step > 0.0);
        let mut held = 0;
        for w in stamps[sound.unwrap()..].windows(2) {
            let rest = |s: &position::Stamp| s.generation == 1 && s.step == 0.0;
            if rest(&w[0]) && rest(&w[1]) {
                let d = w[1].source_frame - w[0].source_frame;
                assert!(d.abs() <= 1.0, "{gap:?}: moved {d} in the rest");
                held += 1;
            }
        }
        assert!(held >= 3, "{gap:?}: no hold seen");
        for w in stamps.windows(2) {
            let d = w[1].source_frame - w[0].source_frame;
            if w[1].wraps == w[0].wraps && w[0].generation == 1 && w[0].step > 0.0 {
                assert!((-1.0..=per_call + 2.0).contains(&d), "{gap:?}: jump {d}");
            }
        }
    }
}

/// `SPEC-LOOP-012` AC5 (`SPEC-LOOP-032` AC2): the count-in at the loop start (beat from
/// the grid) ends one beat before A's audible onset: the track's first click after A is
/// 0.125 s (song) after A. ±2 ms; R3 short below 100 % ±3 ms (owner decision
/// 2026-11-13). The clicks are heard: the gap's rest fades in like sound.
#[test]
fn the_count_in_ends_one_beat_before_a() {
    for (quality, percent) in [
        (Quality::Best, 50.0),
        (Quality::Best, 100.0),
        (Quality::Best, 150.0),
        (Quality::Fast, 50.0),
    ] {
        let speed = percent / 100.0;
        let beat = 0.25 / speed;
        let l = crate::LoopSettings {
            count_in: 4,
            ..crate::LoopSettings::default()
        };
        let (out, _) = extras_run(l, percent, quality, 4.0 * beat + 0.5 / speed + 0.3);
        let mut on = lento_testkit::audible_onsets(&out, RATE);
        on.dedup_by(|t, first| *t - *first < 0.06);
        let at = format!("{quality:?} at {percent}");
        assert!(on.len() >= 5, "{at}: {on:?}");
        for j in 0..3 {
            let d = on[j + 1] - on[j] - beat;
            assert!(d.abs() <= 0.001, "{at}: click {j} {d}");
        }
        let short = quality == Quality::Fast && speed < 1.0;
        let tol = if short { 3.0 } else { 2.0 };
        let d = (on[4] - 0.125 / speed - (on[3] + beat)) * 1e3;
        assert!(d.abs() <= tol, "{at}: A {d:+.2} ms");
    }
}

/// `SPEC-TRAIN-001` AC3 with a gap: the step still lands on the wrap (the gap holds the
/// stretcher's input, so its input frame does not move).
#[test]
fn trainer_steps_land_on_the_wraps_with_a_gap() {
    let pcm = click_song();
    trainer_clicks_at(&pcm, (150.0, 120.0, 30.0), 3, &[150.0, 120.0], 0, 0.2);
    trainer_clicks_at(&pcm, (100.0, 130.0, 30.0), 3, &[100.0, 130.0], 0, 0.2);
}

/// Review fix: a read that ends inside the wrap crossfade counts the wrap before its
/// anchor exists; `wrap_read` keeps predicting the jump there (else the trainer drops its
/// schedule for a block). Read in odd chunks through wraps at a 5 ms crossfade: once
/// read, a wrap's frame is known and never changes.
#[test]
fn the_wrap_frame_is_known_inside_the_crossfade() {
    use lento_dsp::Source;
    let pcm = click_song();
    for chunk in [37, 100, 239, 241, 512] {
        let mut src =
            super::looping::LoopSource::new(lento_decode::Cursor::new(pcm.clone()), RATE, 2);
        let s = lento_types::Time::from_secs;
        let region = lento_types::LoopRegion::new(s(0.5), s(0.6), s(1.5)).value;
        src.seek(24_000);
        src.set_loop(Some(region), 5.0);
        let mut buf = vec![0.0; 2 * chunk];
        let mut seen: Vec<Option<u64>> = vec![None; 6];
        for _ in 0..(30_000 / chunk) {
            assert!(matches!(
                src.read(&mut buf),
                lento_dsp::SourceRead::Frames(_)
            ));
            let n = src.wrapped();
            for (w, known) in seen.iter_mut().enumerate().skip(1) {
                let w = w as u32;
                if w > n {
                    break;
                }
                let at = src.wrap_read(w);
                assert!(
                    at.is_some(),
                    "chunk {chunk}: wrap {w} unknown after it was read"
                );
                assert!(
                    known.is_none() || *known == at,
                    "chunk {chunk}: wrap {w} moved"
                );
                *known = at;
            }
        }
        assert!(src.wrapped() >= 4, "chunk {chunk}");
    }
}
