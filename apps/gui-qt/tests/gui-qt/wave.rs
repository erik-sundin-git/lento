// SPDX-License-Identifier: GPL-3.0-or-later
//! Q3: the waveform presenter (`Wave`, behind `WaveModel`) on a generated song, without Qt:
//! columns per physical pixel, the three zoom paths, redraw tracking, follow; and the
//! `WaveModel` QObject's view properties.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use cxx_qt::CxxQtType;
use lento_engine::Pcm;
use lento_gui_qt::wave::{Feed, Wave, WaveFill, qobject};

/// Low enough that the deepest zoom (1 ms per px) shows fewer frames than pixels.
const RATE: u32 = 800;
const SECS: u32 = 60;

/// A mono 60 s song whose amplitude ramps from 0 to 1: a 100 Hz square wave of height `t / 60`.
fn ramp_song() -> Pcm {
    let n = (RATE * SECS) as usize;
    let samples: Vec<f32> = (0..n)
        .map(|i| {
            let amp = i as f32 / n as f32;
            if (i / 4) % 2 == 0 { amp } else { -amp }
        })
        .collect();
    Pcm::from_interleaved(RATE, 1, &samples).expect("pcm")
}

/// A presenter showing the whole ramp song at `width` logical px, pyramid complete.
fn wave(width: f32) -> Wave {
    let mut w = Wave::new();
    w.set_song(Some(ramp_song()));
    let end = Instant::now() + Duration::from_secs(20);
    while !w.filled() {
        assert!(Instant::now() < end, "pyramid did not fill");
        std::thread::sleep(Duration::from_millis(5));
    }
    w.viewport_mut().set_width(width);
    w.follow(Feed {
        position: 0.0,
        duration: f64::from(SECS),
        playing: false,
        ..Feed::default()
    });
    w
}

fn fill(w: &mut Wave, height: f64, dpr: f64, width: f32) -> (WaveFill, Vec<f32>) {
    let cols = (f64::from(width) * dpr).round() as usize;
    let mut out = vec![f32::NAN; cols * 4 + 8];
    let f = w.fill(height, dpr, &mut out);
    (f, out)
}

#[test]
fn one_column_per_physical_pixel_at_dpr_1_and_1_5() {
    let mut w = wave(800.0);
    for (dpr, cols) in [(1.0, 800), (1.5, 1200)] {
        let (f, out) = fill(&mut w, 100.0, dpr, 800.0);
        assert_eq!(
            f,
            WaveFill {
                vertices: cols * 2,
                lines: false
            },
            "dpr {dpr}"
        );
        // Columns step one physical pixel and stay inside the item (logical px).
        let last_x = out[(cols as usize - 1) * 4];
        assert!((out[4] - (1.0 / dpr) as f32).abs() < 1e-6, "dpr {dpr}");
        assert!((last_x - (cols - 1) as f32 / dpr as f32).abs() < 1e-3);
        assert!(last_x < 800.0);
    }
}

#[test]
fn whole_song_bars_follow_the_generated_envelope() {
    let mut w = wave(600.0);
    let (f, out) = fill(&mut w, 200.0, 1.0, 600.0);
    assert!(!f.lines);
    // Bar half-height in px at column i (centre line y = 100, full scale = 100 px).
    let height_at = |i: usize| (out[i * 4 + 3] - out[i * 4 + 1]) / 2.0;
    let (start, middle, end) = (height_at(3), height_at(300), height_at(596));
    assert!(start < 3.0, "start {start}");
    assert!((middle - 50.0).abs() < 2.0, "middle {middle}");
    assert!((end - 99.5).abs() < 2.0, "end {end}");
    // Bars are centred and never thinner than one physical pixel.
    for i in 0..600 {
        let (top, bottom) = (out[i * 4 + 1], out[i * 4 + 3]);
        assert!(bottom - top >= 1.0 - 1e-4, "column {i}");
        assert!(((top + bottom) / 2.0 - 100.0).abs() < 1.0, "column {i}");
    }
}

#[test]
fn zoom_levels_use_pyramid_raw_and_single_sample_paths() {
    let mut w = wave(500.0);
    // 60 s on 500 px = 96 frames/px: pyramid. 2 s = 3.2 frames/px: raw. 0.5 s (the deepest
    // zoom) = 400 frames on 500 px: single samples, a line strip padded to columns + 2.
    for (span, lines) in [(60.0, false), (2.0, false), (0.5, true)] {
        let vp = w.viewport_mut();
        vp.zoom_to_song();
        vp.zoom_at(250.0, span / 60.0);
        for dpr in [1.0, 1.5] {
            let (f, out) = fill(&mut w, 100.0, dpr, 500.0);
            let cols = (500.0 * dpr) as u32;
            assert_eq!(f.lines, lines, "span {span} dpr {dpr}");
            assert_eq!(f.vertices, if lines { cols + 2 } else { cols * 2 });
            let used = &out[..f.vertices as usize * 2];
            assert!(used.iter().all(|v| v.is_finite()), "span {span} dpr {dpr}");
            assert!(
                out[used.len()..].iter().all(|v| v.is_nan()),
                "wrote past the count"
            );
        }
    }
    // Samples: x runs across the view, from just left of 0 to just right of the width.
    let (f, out) = fill(&mut w, 100.0, 1.0, 500.0);
    let xs: Vec<f32> = out[..f.vertices as usize * 2]
        .iter()
        .step_by(2)
        .copied()
        .collect();
    assert!(
        xs[0] <= 0.0 && *xs.last().expect("x") >= 499.0,
        "{} .. {:?}",
        xs[0],
        xs.last()
    );
    assert!(xs.windows(2).all(|p| p[1] >= p[0]));
}

#[test]
fn no_song_or_a_short_buffer_writes_nothing_past_the_end() {
    let mut empty = Wave::new();
    empty.viewport_mut().set_width(300.0);
    let mut out = vec![0.0; 1208];
    assert_eq!(empty.fill(100.0, 1.0, &mut out), WaveFill::default());
    // A buffer for 10 columns: 10 columns drawn, no panic.
    let mut w = wave(300.0);
    let mut small = vec![0.0; 40];
    assert_eq!(w.fill(100.0, 1.0, &mut small).vertices, 20);
}

#[test]
fn redraw_only_when_the_view_or_the_song_changes() {
    let mut w = wave(400.0);
    assert!(w.take_redraw(), "first frame");
    assert!(!w.take_redraw(), "nothing changed");
    w.viewport_mut().zoom_at(200.0, 0.5);
    assert!(w.take_redraw(), "zoomed");
    assert!(!w.take_redraw());
    w.viewport_mut().set_width(300.0);
    assert!(w.take_redraw(), "resized");
    w.follow(Feed {
        position: 0.0,
        duration: 30.0,
        playing: false,
        ..Feed::default()
    });
    assert!(w.take_redraw(), "other length");
}

#[test]
fn follow_keeps_the_playhead_at_a_third_until_the_user_zooms() {
    let mut w = wave(600.0);
    w.viewport_mut().zoom_at(0.0, 0.1); // 6 s visible
    let feed = |position| Feed {
        position,
        duration: f64::from(SECS),
        playing: true,
        ..Feed::default()
    };
    w.follow(feed(30.0));
    let vp = *w.viewport();
    assert!((vp.start() - (30.0 - vp.span() / 3.0)).abs() < 1e-9);
    w.viewport_mut().pause_follow(); // what `WaveModel.zoomAt` does
    w.follow(feed(40.0));
    assert_eq!(
        w.viewport().start(),
        vp.start(),
        "follow paused by the user"
    );
    // Play again (a pause, then play) resumes follow.
    w.follow(Feed {
        playing: false,
        ..feed(40.0)
    });
    w.follow(feed(40.0));
    assert!((w.viewport().start() - (40.0 - vp.span() / 3.0)).abs() < 1e-9);
}

#[test]
fn wave_model_view_properties_and_redraw_signal() {
    let mut m = qobject::new_wave_model();
    assert!(*m.secs_per_px() > 0.0, "never 0, even without a song");
    let redraws = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&redraws);
    let _c = m.pin_mut().on_redraw(move |_| {
        seen.fetch_add(1, Ordering::Relaxed);
    });
    let starts = Arc::new(AtomicUsize::new(0));
    let s2 = Arc::clone(&starts);
    let _s = m.pin_mut().on_view_start_changed(move |_| {
        s2.fetch_add(1, Ordering::Relaxed);
    });
    m.pin_mut().set_width(1000.0);
    assert_eq!(*m.width(), 1000.0);
    assert_eq!(m.rust().wave().viewport().width(), 1000.0);
    let before = redraws.load(Ordering::Relaxed);
    assert!(before >= 1, "resize redraws");
    // No song: the view is pinned at 0 (nothing to zoom into), so no new redraw.
    m.pin_mut().zoom_at(500.0, 0.5);
    assert_eq!(*m.view_start(), 0.0);
    assert_eq!(redraws.load(Ordering::Relaxed), before);
    assert_eq!(starts.load(Ordering::Relaxed), 0);
    // A null player is ignored.
    // SAFETY: null is allowed by `sync`'s contract.
    unsafe { m.pin_mut().sync(std::ptr::null_mut()) };
    assert!(!*m.filled());
}
