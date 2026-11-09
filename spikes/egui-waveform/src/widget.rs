// SPDX-License-Identifier: GPL-3.0-or-later
//! The thin egui layer: draws `Pyramid::columns` output, the playhead and the A-B loop.

use egui::{Color32, Mesh, Pos2, Rect, Sense, Shape, Stroke, Vec2, pos2};

use crate::peaks::{Pyramid, Source};

/// How the column bars are turned into shapes (measured against each other).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DrawMode {
    /// One `Mesh` with one quad per column: no tessellation work, no feathering.
    Mesh,
    /// One `Shape::line_segment` per column: what naive egui code does.
    Segments,
}

#[derive(Debug)]
pub struct WaveformState {
    pub rate: f64,
    pub frames: f64,
    /// Visible window in seconds.
    pub view_start: f64,
    pub view_len: f64,
    pub loop_ab: Option<(f64, f64)>,
    pub playhead: f64,
    pub mode: DrawMode,
    cols: Vec<Option<(f32, f32)>>,
}

impl WaveformState {
    pub fn new(rate: u32, frames: u64) -> Self {
        let dur = frames as f64 / rate as f64;
        Self {
            rate: rate as f64,
            frames: frames as f64,
            view_start: 0.0,
            view_len: dur,
            loop_ab: None,
            playhead: 0.0,
            mode: DrawMode::Mesh,
            cols: Vec::new(),
        }
    }
    pub fn duration(&self) -> f64 {
        self.frames / self.rate
    }
    /// Zoom around time `anchor` (seconds) by `factor` (<1 zooms in). Limited to 200 ms.
    pub fn zoom(&mut self, anchor: f64, factor: f64) {
        let new_len = (self.view_len * factor).clamp(0.2, self.duration());
        let frac = (anchor - self.view_start) / self.view_len;
        self.view_start = anchor - frac * new_len;
        self.view_len = new_len;
        self.clamp_view();
    }
    pub fn clamp_view(&mut self) {
        self.view_start = self
            .view_start
            .clamp(0.0, (self.duration() - self.view_len).max(0.0));
    }
    fn x_of(&self, rect: Rect, t: f64) -> f32 {
        rect.left() + ((t - self.view_start) / self.view_len) as f32 * rect.width()
    }
    fn t_of(&self, rect: Rect, x: f32) -> f64 {
        self.view_start + ((x - rect.left()) / rect.width()) as f64 * self.view_len
    }
}

const WAVE: Color32 = Color32::from_rgb(90, 170, 230);
const LOOP_FILL: Color32 = Color32::from_rgba_premultiplied(60, 50, 10, 60);
const HANDLE: Color32 = Color32::from_rgb(240, 190, 40);
const PLAYHEAD: Color32 = Color32::from_rgb(240, 80, 70);

/// Draw the waveform and handle zoom (scroll), pan (drag empty area with secondary
/// button), loop creation (primary drag on the waveform) and loop-handle drags.
pub fn waveform(
    ui: &mut egui::Ui,
    st: &mut WaveformState,
    py: &Pyramid,
    src: &dyn Source,
    height: f32,
) {
    let (rect, resp) = ui.allocate_exact_size(
        Vec2::new(ui.available_width(), height),
        Sense::click_and_drag(),
    );
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, Color32::from_gray(24));

    // --- input: zoom around the cursor, pan, loop creation.
    if let Some(p) = resp.hover_pos() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll != 0.0 {
            st.zoom(st.t_of(rect, p.x), (-scroll as f64 / 200.0).exp());
        }
    }
    if resp.dragged_by(egui::PointerButton::Secondary) {
        st.view_start -= resp.drag_delta().x as f64 / rect.width() as f64 * st.view_len;
        st.clamp_view();
    }
    if resp.drag_started_by(egui::PointerButton::Primary) {
        // Start at the press origin, not where the drag threshold was crossed.
        if let Some(p) = ui.input(|i| i.pointer.press_origin()) {
            let t = st.t_of(rect, p.x);
            st.loop_ab = Some((t, t));
        }
    }
    if resp.dragged_by(egui::PointerButton::Primary) {
        if let (Some(p), Some((a, _))) = (resp.interact_pointer_pos(), st.loop_ab) {
            st.loop_ab = Some((a, st.t_of(rect, p.x)));
        }
    }

    // --- waveform columns (one per physical pixel).
    let ppp = ui.ctx().pixels_per_point();
    let width_px = (rect.width() * ppp).round().max(1.0) as usize;
    st.cols.resize(width_px, None);
    let (f0, f1) = (
        st.view_start * st.rate,
        (st.view_start + st.view_len) * st.rate,
    );
    let spp = (f1 - f0) / width_px as f64;
    let lane_h = rect.height() / py.channels as f32;
    let mut mesh = Mesh::default();
    let mut shapes: Vec<Shape> = Vec::new();
    for ch in 0..py.channels {
        let mid = rect.top() + lane_h * (ch as f32 + 0.5);
        let amp = lane_h * 0.45;
        if spp < 1.0 {
            // Deep zoom: sample polyline (and dots when very sparse).
            let first = f0.floor().max(0.0) as u64;
            let last = (f1.ceil() as u64).min(py.valid_frames());
            let pts: Vec<Pos2> = (first..last)
                .map(|f| {
                    pos2(
                        st.x_of(rect, f as f64 / st.rate),
                        mid - src.sample(ch, f) * amp,
                    )
                })
                .collect();
            if spp < 0.2 {
                for p in &pts {
                    shapes.push(Shape::circle_filled(*p, 2.0, WAVE));
                }
            }
            shapes.push(Shape::line(pts, Stroke::new(1.0, WAVE)));
            continue;
        }
        let mut cols = std::mem::take(&mut st.cols);
        py.columns(src, ch, f0, f1, &mut cols);
        let w = 1.0 / ppp;
        for (i, c) in cols.iter().enumerate() {
            let x = rect.left() + i as f32 * w;
            match c {
                Some((mn, mx)) => {
                    let (y0, y1) = (mid - mx * amp, (mid - mn * amp).max(mid - mx * amp + w));
                    match st.mode {
                        DrawMode::Mesh => mesh.add_colored_rect(
                            Rect::from_min_max(pos2(x, y0), pos2(x + w, y1)),
                            WAVE,
                        ),
                        DrawMode::Segments => shapes.push(Shape::line_segment(
                            [pos2(x + 0.5 * w, y0), pos2(x + 0.5 * w, y1)],
                            Stroke::new(w, WAVE),
                        )),
                    }
                }
                None => mesh.add_colored_rect(
                    Rect::from_min_max(pos2(x, mid - 1.0), pos2(x + w, mid + 1.0)),
                    Color32::from_gray(70),
                ),
            }
        }
        st.cols = cols;
    }
    painter.add(Shape::mesh(mesh));
    painter.extend(shapes);

    // --- A-B loop overlay with draggable handles.
    if let Some((a, b)) = st.loop_ab {
        let (xa, xb) = (st.x_of(rect, a.min(b)), st.x_of(rect, a.max(b)));
        painter.rect_filled(
            Rect::from_x_y_ranges(xa..=xb, rect.y_range()),
            0.0,
            LOOP_FILL,
        );
        let mut new = (a.min(b), a.max(b));
        for (k, x) in [(0, xa), (1, xb)] {
            let hr =
                Rect::from_center_size(pos2(x, rect.center().y), Vec2::new(10.0, rect.height()));
            let id = resp.id.with(("loop-handle", k));
            let h = ui.interact(hr, id, Sense::drag());
            if h.hovered() || h.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if h.dragged() {
                let t = st
                    .t_of(rect, x + h.drag_delta().x)
                    .clamp(0.0, st.duration());
                if k == 0 { new.0 = t } else { new.1 = t }
            }
            painter.line_segment(
                [pos2(x, rect.top()), pos2(x, rect.bottom())],
                Stroke::new(2.0, HANDLE),
            );
            painter.rect_filled(
                Rect::from_center_size(pos2(x, rect.top() + 6.0), Vec2::splat(10.0)),
                2.0,
                HANDLE,
            );
        }
        st.loop_ab = Some(new);
    }

    // --- playhead.
    let xp = st.x_of(rect, st.playhead);
    if rect.x_range().contains(xp) {
        painter.line_segment(
            [pos2(xp, rect.top()), pos2(xp, rect.bottom())],
            Stroke::new(1.5, PLAYHEAD),
        );
    }
}

/// A fake transport clock: plays at `speed` from `t0`, wrapping inside the loop if set.
#[derive(Debug)]
pub struct FakeClock {
    start: std::time::Instant,
    pub speed: f64,
}

impl Default for FakeClock {
    fn default() -> Self {
        Self {
            start: std::time::Instant::now(),
            speed: 1.0,
        }
    }
}

impl FakeClock {
    pub fn position(&self, loop_ab: Option<(f64, f64)>, duration: f64) -> f64 {
        let t = self.start.elapsed().as_secs_f64() * self.speed;
        match loop_ab {
            Some((a, b)) if b - a > 0.01 && t > a => a + (t - a) % (b - a),
            _ => t % duration,
        }
    }
}
