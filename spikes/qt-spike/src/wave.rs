// SPDX-License-Identifier: GPL-3.0-or-later
//! The Rust side of the C++ `WaveformItem`: a global song + peak pyramid and the column
//! query the item calls from `updatePolish()` (GUI thread).

use std::cell::RefCell;
use std::sync::{Arc, OnceLock};

use crate::peaks::{Pcm, Pyramid, Source, Synth, build_progressively};

#[cxx::bridge(namespace = "spike")]
pub mod ffi {
    extern "Rust" {
        /// Fill `out` with `[min, max]` pairs: `cols` columns for channel 0, then `cols` for
        /// channel 1, ... over `[view_start, view_start + view_len)` seconds. Columns not yet
        /// decoded get `min = max = 0`. Returns the channel count.
        fn wave_fill(view_start: f64, view_len: f64, cols: usize, out: &mut [f32]) -> usize;
        fn wave_channels() -> usize;
        fn wave_duration() -> f64;
        /// Fraction of the song the pyramid covers (0..=1).
        fn wave_valid() -> f64;
    }

    unsafe extern "C++" {
        include!("qt-spike/cpp/waveformitem.h");
        /// Registers `WaveformItem` as QML type `SpikeWave 1.0`.
        fn register_waveform_item();
    }
}

pub struct Song {
    pub src: Arc<Pcm>,
    pub py: Arc<Pyramid>,
    pub rate: f64,
}

static SONG: OnceLock<Song> = OnceLock::new();

/// Render the synthetic 10-minute song and start filling the pyramid in the background.
/// Returns the fill thread so the screenshot mode can wait for a complete pyramid.
pub fn init() -> std::thread::JoinHandle<()> {
    let synth = Synth::ten_minutes();
    let src = Arc::new(Pcm::render(&synth));
    let py = Arc::new(Pyramid::new(src.frames(), src.channels()));
    let (p2, s2) = (py.clone(), src.clone());
    let h = std::thread::spawn(move || build_progressively(&p2, &*s2, 48_000));
    let _ = SONG.set(Song {
        src,
        py,
        rate: synth.rate as f64,
    });
    h
}

fn song() -> &'static Song {
    SONG.get().expect("wave::init first")
}

thread_local! {
    static SCRATCH: RefCell<Vec<Option<(f32, f32)>>> = const { RefCell::new(Vec::new()) };
}

fn wave_fill(view_start: f64, view_len: f64, cols: usize, out: &mut [f32]) -> usize {
    let s = song();
    let chs = s.py.channels;
    if cols == 0 || out.len() < cols * 2 * chs {
        return chs;
    }
    let (f0, f1) = (view_start * s.rate, (view_start + view_len) * s.rate);
    SCRATCH.with_borrow_mut(|v| {
        v.resize(cols, None);
        for ch in 0..chs {
            s.py.columns(&*s.src, ch, f0, f1, v);
            let o = &mut out[ch * cols * 2..(ch + 1) * cols * 2];
            for (i, c) in v.iter().enumerate() {
                let (mn, mx) = c.unwrap_or((0.0, 0.0));
                o[2 * i] = mn;
                o[2 * i + 1] = mx;
            }
        }
    });
    chs
}

fn wave_channels() -> usize {
    song().py.channels
}

fn wave_duration() -> f64 {
    let s = song();
    s.src.frames() as f64 / s.rate
}

fn wave_valid() -> f64 {
    let s = song();
    s.py.valid_frames() as f64 / s.src.frames() as f64
}
