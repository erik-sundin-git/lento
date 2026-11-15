// SPDX-License-Identifier: GPL-3.0-or-later
//! The visible window of the detail waveform (SPEC-GUI-002 AC3 to AC5).
//!
//! Pure arithmetic: times are seconds of the original song, positions are horizontal
//! pixels (points) from the left edge of the waveform. No toolkit types.

/// Deepest zoom: 1 ms per pixel.
pub const MIN_SECS_PER_PX: f64 = 0.001;
/// Where follow mode keeps the playhead, as a fraction of the width from the left.
pub const FOLLOW_FRACTION: f64 = 1.0 / 3.0;
/// Fraction of the loop length left free on each side by [`Viewport::zoom_to_loop`].
const LOOP_MARGIN: f64 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    duration: f64,
    width: f64,
    start: f64,
    secs_per_px: f64,
    follow: bool,
    paused: bool,
}

impl Viewport {
    /// A viewport showing the whole song. Follow mode starts on.
    pub fn new(duration: f64, width_px: f32) -> Self {
        let mut v = Self {
            duration: duration.max(0.0),
            width: f64::from(width_px).max(1.0),
            start: 0.0,
            secs_per_px: 0.0,
            follow: true,
            paused: false,
        };
        v.zoom_to_song();
        v
    }

    pub fn start(&self) -> f64 {
        self.start
    }

    pub fn secs_per_px(&self) -> f64 {
        self.secs_per_px
    }

    /// Seconds visible.
    pub fn span(&self) -> f64 {
        self.secs_per_px * self.width
    }

    pub fn end(&self) -> f64 {
        self.start + self.span()
    }

    pub fn duration(&self) -> f64 {
        self.duration
    }

    pub fn width(&self) -> f32 {
        self.width as f32
    }

    /// Time under pixel `x`.
    pub fn time_at(&self, x: f32) -> f64 {
        self.start + f64::from(x) * self.secs_per_px
    }

    /// Pixel of time `t` (may lie outside `0..width`).
    pub fn x_at(&self, t: f64) -> f32 {
        ((t - self.start) / self.secs_per_px) as f32
    }

    /// A new song length. Shows the whole song.
    pub fn set_duration(&mut self, duration: f64) {
        self.duration = duration.max(0.0);
        self.zoom_to_song();
    }

    /// The widget was resized: the scale stays, so the span changes.
    pub fn set_width(&mut self, width_px: f32) {
        self.width = f64::from(width_px).max(1.0);
        self.clamp();
    }

    fn max_secs_per_px(&self) -> f64 {
        (self.duration / self.width).max(MIN_SECS_PER_PX)
    }

    fn clamp(&mut self) {
        // A NaN from a caller's input must not stick: fall back to the song start.
        if !self.start.is_finite() {
            self.start = 0.0;
        }
        self.secs_per_px = self
            .secs_per_px
            .clamp(MIN_SECS_PER_PX, self.max_secs_per_px());
        self.start = self
            .start
            .clamp(0.0, (self.duration - self.span()).max(0.0));
    }

    /// Zooms by `factor` (below 1 zooms in) keeping the time under pixel `x` fixed.
    /// The start is clamped to the song, which can move that time only at the edges.
    pub fn zoom_at(&mut self, x: f32, factor: f64) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        if !x.is_finite() {
            return;
        }
        let t = self.time_at(x);
        self.secs_per_px =
            (self.secs_per_px * factor).clamp(MIN_SECS_PER_PX, self.max_secs_per_px());
        self.start = t - f64::from(x) * self.secs_per_px;
        self.clamp();
    }

    /// Scrolls by `dx` pixels (positive moves later in the song), clamped to the song.
    pub fn pan_px(&mut self, dx: f32) {
        if !dx.is_finite() {
            return;
        }
        self.start += f64::from(dx) * self.secs_per_px;
        self.clamp();
    }

    pub fn zoom_to_song(&mut self) {
        self.start = 0.0;
        self.secs_per_px = self.max_secs_per_px();
        self.clamp();
    }

    /// Fits loop `a..b` with a margin on each side. Ignores an empty loop.
    pub fn zoom_to_loop(&mut self, a: f64, b: f64) {
        if b.partial_cmp(&a) != Some(std::cmp::Ordering::Greater) {
            return;
        }
        let pad = (b - a) * LOOP_MARGIN;
        self.secs_per_px = (b - a + 2.0 * pad) / self.width;
        self.start = a - pad;
        self.clamp();
    }

    pub fn follow(&self) -> bool {
        self.follow
    }

    pub fn set_follow(&mut self, on: bool) {
        self.follow = on;
        self.paused = false;
    }

    /// The one key that toggles follow.
    pub fn toggle_follow(&mut self) {
        self.set_follow(!self.follow);
    }

    /// Follow scrolls the view only while on and not paused by the user.
    pub fn follow_active(&self) -> bool {
        self.follow && !self.paused
    }

    /// The user is dragging or scrolling the waveform: follow waits until play.
    pub fn pause_follow(&mut self) {
        self.paused = true;
    }

    /// Play was pressed: follow resumes.
    pub fn on_play(&mut self) {
        self.paused = false;
    }

    /// Keeps the playhead at one third of the width when follow is active.
    pub fn follow_playhead(&mut self, t: f64) {
        if self.follow_active() && t.is_finite() {
            self.start = t - self.span() * FOLLOW_FRACTION;
            self.clamp();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Small seeded generator: tests are reproducible without a crate.
    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self) -> f64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (self.0 >> 11) as f64 / (1u64 << 53) as f64
        }
    }

    #[test]
    fn zoom_keeps_point_under_cursor_fixed() {
        let mut r = Lcg(1);
        for _ in 0..2000 {
            let mut v = Viewport::new(30.0 + r.next() * 600.0, 400.0 + r.next() as f32 * 1500.0);
            for _ in 0..10 {
                v.pan_px((r.next() as f32 - 0.5) * 800.0);
                let x = r.next() as f32 * v.width();
                let t = v.time_at(x);
                v.zoom_at(x, 0.2 + r.next() * 2.0);
                let edge = v.start() == 0.0 || (v.end() - v.duration()).abs() < 1e-9;
                if !edge {
                    assert!((v.time_at(x) - t).abs() < 1e-6, "{} vs {t}", v.time_at(x));
                }
            }
        }
    }

    #[test]
    fn view_stays_inside_song_and_zoom_limits() {
        let mut r = Lcg(2);
        for _ in 0..2000 {
            let mut v = Viewport::new(10.0 + r.next() * 900.0, 1000.0);
            for _ in 0..20 {
                v.zoom_at(r.next() as f32 * 1000.0, 0.01 + r.next() * 5.0);
                v.pan_px((r.next() as f32 - 0.5) * 1e5);
                assert!(v.start() >= 0.0 && v.end() <= v.duration() + 1e-9);
                assert!(v.secs_per_px() >= MIN_SECS_PER_PX - 1e-12);
            }
        }
    }

    #[test]
    fn zoom_range_is_whole_song_to_1ms() {
        let mut v = Viewport::new(300.0, 1000.0);
        assert_eq!((v.start(), v.span()), (0.0, 300.0));
        v.zoom_at(500.0, 1e-9);
        assert_eq!(v.secs_per_px(), MIN_SECS_PER_PX);
        v.zoom_at(500.0, 1e9);
        assert!((v.span() - 300.0).abs() < 1e-9);
    }

    #[test]
    fn follow_keeps_playhead_at_one_third() {
        let mut v = Viewport::new(300.0, 1000.0);
        v.zoom_at(0.0, 0.05); // span 15 s
        v.follow_playhead(100.0);
        assert!((v.x_at(100.0) - 1000.0 / 3.0).abs() < 1e-3);
        v.follow_playhead(0.5); // near the start: clamped, never negative
        assert_eq!(v.start(), 0.0);
        v.follow_playhead(299.0);
        assert!((v.end() - 300.0).abs() < 1e-9);
    }

    #[test]
    fn follow_pauses_on_user_scroll_and_resumes_on_play() {
        let mut v = Viewport::new(300.0, 1000.0);
        v.zoom_at(0.0, 0.05);
        v.pause_follow();
        v.follow_playhead(100.0);
        assert_eq!(v.start(), 0.0);
        v.on_play();
        v.follow_playhead(100.0);
        assert!(v.start() > 90.0);
        v.set_follow(false);
        v.follow_playhead(200.0);
        assert!(v.start() < 100.0);
        v.toggle_follow();
        assert!(v.follow_active());
    }

    #[test]
    fn zoom_to_loop_and_song() {
        let mut v = Viewport::new(300.0, 1000.0);
        v.zoom_to_loop(100.0, 110.0);
        assert!((v.start() - 99.0).abs() < 1e-9 && (v.span() - 12.0).abs() < 1e-9);
        v.zoom_to_loop(5.0, 5.0); // empty: unchanged
        assert!((v.span() - 12.0).abs() < 1e-9);
        v.zoom_to_song();
        assert_eq!((v.start(), v.span()), (0.0, 300.0));
    }

    #[test]
    fn non_finite_input_is_ignored() {
        let mut v = Viewport::new(100.0, 1000.0);
        v.zoom_at(500.0, 0.5);
        let before = v;
        v.pan_px(f32::NAN);
        v.zoom_at(f32::NAN, 0.5);
        v.follow_playhead(f64::NAN);
        assert_eq!(v, before);
        assert!(v.time_at(0.0).is_finite());
    }
}
