// SPDX-License-Identifier: GPL-3.0-or-later
//! The detail waveform (qt6-rewrite-plan section 3): [`Wave`], a plain-Rust presenter over
//! `lento_control`'s `WaveSource` (the song's peak pyramid) and `Viewport` (zoom, pan, follow),
//! and `WaveModel`, the thin QObject the C++ `WaveformItem` reads.
//!
//! Threads: everything here runs on the GUI thread. `WaveformItem::updatePolish()` calls
//! [`Wave::fill`] (through `WaveModel::fill`) to write the vertices into the item's own reused
//! buffer; `updatePaintNode()` on the render thread only copies that buffer. The pyramid is
//! filled by control's `wave-fill` thread through atomics.

// cxx-qt 0.10 generates a public handler type per `#[qsignal]` without `Debug`; the
// attribute is not allowed on the bridge module itself.
#![allow(missing_debug_implementations)]

use std::time::Instant;

use lento_control::{Viewport, WaveColumns, WaveSource};
use lento_engine::{Engine, Pcm};

use crate::wave_input::{self, Input, Out};

/// What the waveform follows from the player each tick (seconds of the song).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Feed {
    pub position: f64,
    pub duration: f64,
    pub playing: bool,
    /// The loop being shown (`None` without one); gestures hit-test against it.
    pub loop_ab: Option<(f64, f64)>,
}

/// Everything a drawn frame depends on, apart from the item's height and dpr (the item
/// re-polishes itself when those change).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Drawn {
    start: f64,
    secs_per_px: f64,
    width: f32,
    valid_frames: u64,
    duration: f64,
}

/// The detail waveform's state behind `WaveModel`.
#[derive(Debug)]
pub struct Wave {
    source: WaveSource,
    viewport: Viewport,
    /// `(min, max)` columns, reused between frames.
    cols: Vec<(f32, f32)>,
    duration: f64,
    playing: bool,
    loop_ab: Option<(f64, f64)>,
    input: Input,
    drawn: Option<Drawn>,
}

impl Default for Wave {
    fn default() -> Self {
        Wave {
            source: WaveSource::new(),
            viewport: Viewport::new(0.0, 1.0),
            cols: Vec::new(),
            duration: 0.0,
            playing: false,
            loop_ab: None,
            input: Input::default(),
            drawn: None,
        }
    }
}

impl Wave {
    pub fn new() -> Self {
        Self::default()
    }

    /// Per tick: follow the engine's song (`WaveSource::sync`, cheap) and the player.
    pub fn sync(&mut self, engine: &Engine, feed: Feed) {
        self.source.sync(engine);
        self.follow(feed);
    }

    /// Show `pcm` (tests; the app follows the engine with [`Wave::sync`]).
    pub fn set_song(&mut self, pcm: Option<Pcm>) {
        self.source.set_song(pcm);
    }

    /// The player's position, length and play state: a new length shows the whole song,
    /// play resumes follow, and follow keeps the playhead at a third of the width.
    pub fn follow(&mut self, feed: Feed) {
        if feed.duration != self.duration {
            self.duration = feed.duration;
            self.viewport.set_duration(feed.duration);
        }
        if feed.playing && !self.playing {
            self.viewport.on_play();
        }
        self.playing = feed.playing;
        self.loop_ab = feed.loop_ab;
        self.viewport.follow_playhead(feed.position);
    }

    /// Which flag is under `(x, y)`: `Some(true)` is A (SPEC-GUI-010).
    pub fn flag_at(&self, x: f32, y: f32) -> Option<bool> {
        wave_input::flag_at(&self.viewport, self.loop_ab, x, y)
    }

    /// Button down (logical px); the view stops following the playhead.
    pub fn press(&mut self, x: f32, y: f32, shift: bool) {
        self.input.press(&self.viewport, self.loop_ab, x, y, shift);
        if self.input.active() {
            self.viewport.pause_follow();
        }
    }

    pub fn drag(&mut self, x: f32) -> Out {
        self.input.drag(&self.viewport, x)
    }

    pub fn release(&mut self, x: f32, free: bool) -> Out {
        self.input.release(&self.viewport, x, free)
    }

    /// Double-click: ends the gesture the second press began.
    pub fn double_click(&mut self, x: f32) -> Out {
        self.input.double_click(&self.viewport, self.loop_ab, x)
    }

    /// Abandon the gesture (the pointer grab was lost); nothing was sent, so nothing to undo.
    pub fn cancel(&mut self) {
        self.input.cancel();
    }

    /// Wheel at `x`: scroll, or zoom around the pointer with Ctrl.
    pub fn wheel(&mut self, x: f32, dx: f64, dy: f64, ctrl: bool) {
        wave_input::wheel(&mut self.viewport, x, dx, dy, ctrl);
    }

    /// Scrolls so that song time `t` is in the middle of the view.
    pub fn center_on(&mut self, t: f64) {
        let mid = self.viewport.start() + self.viewport.span() / 2.0;
        let px = (t - mid) / self.viewport.secs_per_px();
        self.viewport.pan_px(px as f32);
        self.viewport.pause_follow();
    }

    pub fn viewport(&self) -> &Viewport {
        &self.viewport
    }

    /// Zoom, pan and width changes go straight to the viewport.
    pub fn viewport_mut(&mut self) -> &mut Viewport {
        &mut self.viewport
    }

    /// True once the whole song is in the pyramid (false without a song).
    pub fn filled(&self) -> bool {
        self.source.pcm().is_some() && !self.source.is_filling()
    }

    /// True when the drawn waveform is out of date (view moved, more of the song decoded,
    /// other song); the next call returns false until something changes again.
    pub fn take_redraw(&mut self) -> bool {
        let now = Drawn {
            start: self.viewport.start(),
            secs_per_px: self.viewport.secs_per_px(),
            width: self.viewport.width(),
            valid_frames: self.source.valid_frames(),
            duration: self.duration,
        };
        let changed = self.drawn != Some(now);
        self.drawn = Some(now);
        changed
    }

    /// The columns of the current view at `dpr` physical pixels per logical one: one per
    /// physical pixel (`width * dpr`), at most `max` of them. Reuses the column buffer.
    pub fn columns(&mut self, dpr: f64, max: usize) -> (WaveColumns, &[(f32, f32)]) {
        let n = (f64::from(self.viewport.width()) * dpr).round().max(0.0) as usize;
        let view = self.viewport.start()..self.viewport.end();
        let kind = self.source.columns(view, n.min(max), &mut self.cols);
        (kind, &self.cols)
    }

    /// Writes the vertices of the current view into `out` as `x, y` pairs in logical pixels
    /// of an item `height` tall. Bars: a triangle strip, two vertices (max, min) per physical
    /// pixel column, at least one physical pixel tall. Fewer frames than pixels: a line strip
    /// through the samples, padded with its last point to `columns + 2` vertices so the count
    /// stays fixed while zooming (no reallocation on the render thread). Never writes past
    /// `out`; no allocation once the column buffer has grown to the width.
    pub fn fill(&mut self, height: f64, dpr: f64, out: &mut [f32]) -> WaveFill {
        let dpr = if dpr.is_finite() && dpr > 0.0 {
            dpr
        } else {
            1.0
        };
        let rate = self
            .source
            .pcm()
            .map_or(1.0, |p| f64::from(p.sample_rate()));
        let vp = self.viewport;
        let (mid, half, px) = (height as f32 * 0.5, height as f32 * 0.5, (1.0 / dpr) as f32);
        let (kind, cols) = self.columns(dpr, out.len() / 4);
        match kind {
            WaveColumns::Bars(_) => {
                for ((i, &(lo, hi)), v) in cols.iter().enumerate().zip(out.as_chunks_mut::<4>().0) {
                    let (x, top) = (i as f32 * px, mid - hi * half);
                    let bottom = (mid - lo * half).max(top + px);
                    *v = [x, top, x, bottom];
                }
                WaveFill {
                    vertices: (cols.len() * 2) as u32,
                    lines: false,
                }
            }
            WaveColumns::Samples { first } => {
                let n = (f64::from(vp.width()) * dpr).round().max(0.0) as usize;
                let count = (n + 2).min(out.len() / 2);
                let Some(last) = cols.len().checked_sub(1) else {
                    return WaveFill::default();
                };
                for (k, v) in out
                    .as_chunks_mut::<2>()
                    .0
                    .iter_mut()
                    .take(count)
                    .enumerate()
                {
                    let k = k.min(last);
                    let (lo, hi) = cols[k];
                    let x = vp.x_at((first + k as u64) as f64 / rate);
                    *v = [x, mid - (lo + hi) * 0.5 * half];
                }
                WaveFill {
                    vertices: count as u32,
                    lines: true,
                }
            }
        }
    }
}

#[cxx_qt::bridge]
pub mod qobject {
    /// What [`super::Wave::fill`] wrote: `vertices` points; a line strip when `lines`, else a
    /// triangle strip.
    #[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
    struct WaveFill {
        vertices: u32,
        lines: bool,
    }

    // SAFETY: only declares `QString` as cxx-qt-lib's own type; no foreign function here.
    unsafe extern "C++" {
        include!("cxx-qt-lib/qstring.h");
        type QString = cxx_qt_lib::QString;
    }

    // SAFETY: declares `PlayerModel`, defined by the `player` bridge; no function here.
    unsafe extern "C++" {
        include!("lento-gui-qt/src/player.cxxqt.h");
        type PlayerModel = crate::player::qobject::PlayerModel;
    }

    // Creating a QObject from Rust (presenter tests).
    // SAFETY: cxx-qt-lib's `make_unique` takes no arguments and returns an owned object.
    #[namespace = "rust::cxxqtlib1"]
    unsafe extern "C++" {
        include!("cxx-qt-lib/common.h");
        #[cxx_name = "make_unique"]
        fn new_wave_model() -> UniquePtr<WaveModel>;
    }

    extern "RustQt" {
        /// The detail waveform's data, seen by QML as `WaveModel { }` and read by the C++
        /// `WaveformItem`. `width` is the item's width in logical pixels (bind it); the view
        /// properties map song seconds to x: `x = (t - viewStart) / secsPerPx`.
        #[qobject]
        #[qml_element]
        #[qproperty(f64, width, READ, WRITE = set_width, NOTIFY)]
        #[qproperty(f64, view_start, cxx_name = "viewStart", READ, NOTIFY)]
        #[qproperty(f64, secs_per_px, cxx_name = "secsPerPx", READ, NOTIFY)]
        #[qproperty(bool, filled, READ, NOTIFY)]
        #[qproperty(f64, preview_a, cxx_name = "previewA", READ, NOTIFY)]
        #[qproperty(f64, preview_b, cxx_name = "previewB", READ, NOTIFY)]
        type WaveModel = super::WaveModelRust;

        /// Follow `player` (connect to its `ticked` signal). Null: ignored.
        ///
        /// # Safety
        /// `player` is null or points to a live `PlayerModel` for the duration of the call
        /// (QML passes the object itself, synchronously, on the GUI thread).
        #[qinvokable]
        unsafe fn sync(self: Pin<&mut WaveModel>, player: *mut PlayerModel);
        /// The `width` property's setter: the viewport keeps its scale (so the span changes).
        #[cxx_name = "setWidth"]
        fn set_width(self: Pin<&mut WaveModel>, width: f64);
        /// Zoom by `factor` (below 1 zooms in) around logical x; pauses follow until play.
        #[qinvokable]
        #[cxx_name = "zoomAt"]
        fn zoom_at(self: Pin<&mut WaveModel>, x: f64, factor: f64);
        /// Scroll by `dx` logical pixels (positive: later); pauses follow until play.
        #[qinvokable]
        fn pan(self: Pin<&mut WaveModel>, dx: f64);
        #[qinvokable]
        #[cxx_name = "zoomToSong"]
        fn zoom_to_song(self: Pin<&mut WaveModel>);
        /// Button down at logical `(x, y)` in the item (Q4, SPEC-GUI-010): grabs a flag, extends
        /// (`shift`) or starts a loop or a click. Results come as `gesture` signals.
        #[qinvokable]
        fn press(self: Pin<&mut WaveModel>, x: f64, y: f64, shift: bool);
        /// Pointer moved with the button down (a preview only).
        #[qinvokable]
        fn drag(self: Pin<&mut WaveModel>, x: f64);
        /// Button up.
        #[qinvokable]
        fn release(self: Pin<&mut WaveModel>, x: f64, ctrl: bool);
        /// The pointer grab was lost: drop the gesture and its preview.
        #[qinvokable]
        fn cancel(self: Pin<&mut WaveModel>);
        /// Double-click at `x`: a plain press inside the loop emits `gesture("toggleLoop")`.
        #[qinvokable]
        #[cxx_name = "doubleClick"]
        fn double_click(self: Pin<&mut WaveModel>, x: f64);
        /// Wheel at `x` (angle deltas): scrolls; `ctrl` zooms around the pointer.
        #[qinvokable]
        fn wheel(self: Pin<&mut WaveModel>, x: f64, dx: f64, dy: f64, ctrl: bool);
        /// -1 none, 0 the A flag, 1 the B flag under `(x, y)` (cursor feedback).
        #[qinvokable]
        #[cxx_name = "grabAt"]
        fn grab_at(self: &WaveModel, x: f64, y: f64) -> i32;
        /// Song seconds under logical x.
        #[qinvokable]
        #[cxx_name = "timeAt"]
        fn time_at(self: &WaveModel, x: f64) -> f64;
        /// Scroll so `t` (seconds) is in the middle of the view.
        #[qinvokable]
        #[cxx_name = "centerOn"]
        fn center_on(self: Pin<&mut WaveModel>, t: f64);
        /// Microseconds the last `fill` took (GUI thread; the frame-time smoke reads it).
        #[qinvokable]
        #[cxx_name = "fillMicros"]
        fn fill_micros(self: &WaveModel) -> f64;
        /// C++ only (`WaveformItem::updatePolish`): the vertices into `out`.
        fn fill(self: Pin<&mut WaveModel>, height: f64, dpr: f64, out: &mut [f32]) -> WaveFill;

        /// A gesture step for the view to forward to `PlayerModel`: `kind` is `seek` (a),
        /// `flagA`/`flagB` (a: time), `newLoop` (a, b),
        /// `extend` (a: time) or `toggleLoop`; `free` = Ctrl (no snapping). Done by control.
        #[qsignal]
        fn gesture(self: Pin<&mut WaveModel>, kind: QString, a: f64, b: f64, free: bool);

        // The drawn waveform is out of date: `WaveformItem` polishes.
        #[qsignal]
        fn redraw(self: Pin<&mut WaveModel>);
    }

    impl cxx_qt::Initialize for WaveModel {}
}

pub use qobject::WaveFill;

use core::pin::Pin;
use cxx_qt::CxxQtType;
use cxx_qt_lib::QString;

/// Rust state behind `WaveModel`: the properties as last emitted, and the presenter.
#[derive(Debug, Default)]
pub struct WaveModelRust {
    width: f64,
    view_start: f64,
    secs_per_px: f64,
    filled: bool,
    /// The loop being drawn, moved or extended (-1: none); never sent to the engine.
    preview_a: f64,
    preview_b: f64,
    fill_us: f64,
    wave: Wave,
}

impl WaveModelRust {
    pub fn wave(&self) -> &Wave {
        &self.wave
    }
}

impl cxx_qt::Initialize for qobject::WaveModel {
    fn initialize(mut self: Pin<&mut Self>) {
        let mut r = self.as_mut().rust_mut();
        (r.preview_a, r.preview_b) = (-1.0, -1.0);
        self.publish(); // `secsPerPx` is never 0, even before the first sync
    }
}

impl qobject::WaveModel {
    /// Follow the player's engine and state.
    ///
    /// # Safety
    /// See the bridge: `player` is null or live for the call.
    pub unsafe fn sync(mut self: Pin<&mut Self>, player: *mut qobject::PlayerModel) {
        // SAFETY: the caller guarantees null or a live object; only shared access, on the GUI
        // thread. `PlayerModel` emits `ticked` (the only caller, via QML) from a queued call
        // after `tick` returned, so no `Pin<&mut PlayerModel>` is live during this borrow.
        let Some(model) = (unsafe { player.as_ref() }) else {
            return;
        };
        let Some(p) = model.rust().player() else {
            return;
        };
        let s = p.shown();
        let feed = Feed {
            position: s.position,
            duration: s.duration,
            playing: s.playing,
            loop_ab: (s.loop_a >= 0.0 && s.loop_b > s.loop_a).then_some((s.loop_a, s.loop_b)),
        };
        self.as_mut().rust_mut().wave.sync(p.engine(), feed);
        self.publish();
    }

    pub fn set_width(mut self: Pin<&mut Self>, width: f64) {
        if width == self.width {
            return;
        }
        self.as_mut().rust_mut().width = width;
        self.as_mut()
            .rust_mut()
            .wave
            .viewport_mut()
            .set_width(width as f32);
        self.as_mut().width_changed();
        self.publish();
    }

    pub fn zoom_at(mut self: Pin<&mut Self>, x: f64, factor: f64) {
        let mut r = self.as_mut().rust_mut();
        r.wave.viewport_mut().zoom_at(x as f32, factor);
        r.wave.viewport_mut().pause_follow();
        self.publish();
    }

    pub fn pan(mut self: Pin<&mut Self>, dx: f64) {
        let mut r = self.as_mut().rust_mut();
        r.wave.viewport_mut().pan_px(dx as f32);
        r.wave.viewport_mut().pause_follow();
        self.publish();
    }

    pub fn zoom_to_song(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().wave.viewport_mut().zoom_to_song();
        self.publish();
    }

    pub fn press(mut self: Pin<&mut Self>, x: f64, y: f64, shift: bool) {
        self.as_mut()
            .rust_mut()
            .wave
            .press(x as f32, y as f32, shift);
    }

    pub fn drag(mut self: Pin<&mut Self>, x: f64) {
        let out = self.as_mut().rust_mut().wave.drag(x as f32);
        self.emit(out);
    }

    pub fn release(mut self: Pin<&mut Self>, x: f64, ctrl: bool) {
        let out = self.as_mut().rust_mut().wave.release(x as f32, ctrl);
        self.as_mut().set_preview(-1.0, -1.0);
        self.emit(out);
    }

    pub fn double_click(mut self: Pin<&mut Self>, x: f64) {
        let out = self.as_mut().rust_mut().wave.double_click(x as f32);
        self.as_mut().set_preview(-1.0, -1.0);
        self.emit(out);
    }

    pub fn cancel(mut self: Pin<&mut Self>) {
        self.as_mut().rust_mut().wave.cancel();
        self.set_preview(-1.0, -1.0);
    }

    fn set_preview(mut self: Pin<&mut Self>, a: f64, b: f64) {
        if a != self.preview_a {
            self.as_mut().rust_mut().preview_a = a;
            self.as_mut().preview_a_changed();
        }
        if b != self.preview_b {
            self.as_mut().rust_mut().preview_b = b;
            self.as_mut().preview_b_changed();
        }
    }

    pub fn wheel(mut self: Pin<&mut Self>, x: f64, dx: f64, dy: f64, ctrl: bool) {
        self.as_mut().rust_mut().wave.wheel(x as f32, dx, dy, ctrl);
        self.publish();
    }

    pub fn grab_at(&self, x: f64, y: f64) -> i32 {
        match self.wave.flag_at(x as f32, y as f32) {
            Some(true) => 0,
            Some(false) => 1,
            None => -1,
        }
    }

    pub fn time_at(&self, x: f64) -> f64 {
        self.wave.viewport().time_at(x as f32)
    }

    pub fn center_on(mut self: Pin<&mut Self>, t: f64) {
        self.as_mut().rust_mut().wave.center_on(t);
        self.publish();
    }

    /// Hands a gesture step to the view (`gesture` signal).
    fn emit(self: Pin<&mut Self>, out: Out) {
        let (kind, a, b, free) = match out {
            Out::None => return,
            Out::Seek(t) => ("seek", t, 0.0, false),
            Out::Preview { a, b } => return self.set_preview(a, b),
            Out::Flag { is_a, t, free } => (if is_a { "flagA" } else { "flagB" }, t, 0.0, free),
            Out::NewLoop { from, to, free } => ("newLoop", from, to, free),
            Out::Extend { to, free } => ("extend", to, 0.0, free),
            Out::ToggleLoop => ("toggleLoop", 0.0, 0.0, false),
        };
        self.gesture(QString::from(kind), a, b, free);
    }

    pub fn fill_micros(&self) -> f64 {
        self.fill_us
    }

    pub fn fill(mut self: Pin<&mut Self>, height: f64, dpr: f64, out: &mut [f32]) -> WaveFill {
        let t = Instant::now();
        let mut r = self.as_mut().rust_mut();
        let f = r.wave.fill(height, dpr, out);
        r.fill_us = t.elapsed().as_secs_f64() * 1e6;
        f
    }

    /// Emits the properties that changed, and `redraw` when the waveform is out of date.
    fn publish(mut self: Pin<&mut Self>) {
        let mut r = self.as_mut().rust_mut();
        let vp = *r.wave.viewport();
        let filled = r.wave.filled();
        let redraw = r.wave.take_redraw();
        let start = (vp.start() != r.view_start).then(|| r.view_start = vp.start());
        let spp = (vp.secs_per_px() != r.secs_per_px).then(|| r.secs_per_px = vp.secs_per_px());
        let fill = (filled != r.filled).then(|| r.filled = filled);
        if start.is_some() {
            self.as_mut().view_start_changed();
        }
        if spp.is_some() {
            self.as_mut().secs_per_px_changed();
        }
        if fill.is_some() {
            self.as_mut().filled_changed();
        }
        if redraw {
            self.redraw();
        }
    }
}
