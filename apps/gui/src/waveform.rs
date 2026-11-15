// SPDX-License-Identifier: GPL-3.0-or-later
//! The overview strip and the detail waveform (SPEC-GUI-001, SPEC-GUI-002, ADR 0004).
//!
//! Bars are one `egui::Mesh` (one quad per physical pixel) built from `PeakPyramid::columns`.
//! The pyramid's finest level is 64 frames; below that the bars are blocky until M3-05 gives
//! the GUI the song PCM for the raw path. Loop, pre-roll and grid come in as plain inputs.

use std::sync::Arc;

use egui::{Align2, Color32, FontId, Mesh, Pos2, Rect, Sense, Shape, Stroke, pos2, vec2};
use slowdown_control::Viewport;
use slowdown_engine::PeakPyramid;

use crate::theme::Tokens;

/// Everything the two waveform widgets draw and scroll.
#[derive(Debug)]
pub struct WaveView {
    pyramid: Option<Arc<PeakPyramid>>,
    rate: f64,
    pub viewport: Viewport,
    /// Heard position in seconds.
    pub playhead: f64,
    /// Active loop `(a, b)` in seconds.
    pub loop_ab: Option<(f64, f64)>,
    /// Pre-roll length in seconds, shown before A.
    pub pre_roll: f64,
    /// Tempo grid lines in seconds.
    pub grid: Vec<f64>,
    cols: Vec<(f32, f32)>,
}

impl Default for WaveView {
    fn default() -> Self {
        Self {
            pyramid: None,
            rate: 44_100.0,
            viewport: Viewport::new(0.0, 1.0),
            playhead: 0.0,
            loop_ab: None,
            pre_roll: 0.0,
            grid: Vec::new(),
            cols: Vec::new(),
        }
    }
}

fn alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

/// One bar per column: a quad from the column's min to its max, at least one pixel tall.
fn bars(rect: Rect, cols: &[(f32, f32)], ppp: f32, color: Color32) -> Mesh {
    let mut mesh = Mesh::default();
    mesh.reserve_triangles(cols.len() * 2);
    mesh.reserve_vertices(cols.len() * 4);
    let (mid, half, px) = (rect.center().y, rect.height() * 0.5, 1.0 / ppp);
    for (i, &(lo, hi)) in cols.iter().enumerate() {
        let x = rect.left() + i as f32 * px;
        let (top, bottom) = (mid - hi * half, mid - lo * half);
        let bottom = bottom.max(top + px);
        mesh.add_colored_rect(
            Rect::from_min_max(pos2(x, top), pos2(x + px, bottom)),
            color,
        );
    }
    mesh
}

impl WaveView {
    /// A new song. The duration is the pyramid's capacity over `rate`, so build the
    /// pyramid with the exact frame count.
    pub fn set_song(&mut self, pyramid: Arc<PeakPyramid>, rate: u32) {
        self.rate = f64::from(rate);
        self.viewport
            .set_duration(pyramid.capacity_frames() as f64 / self.rate);
        self.pyramid = Some(pyramid);
    }

    pub fn duration(&self) -> f64 {
        self.viewport.duration()
    }

    /// Queries the pyramid for `view` and builds the bar mesh over `rect`.
    fn column_mesh(&mut self, view: &Viewport, rect: Rect, ppp: f32, color: Color32) -> Mesh {
        let Some(py) = &self.pyramid else {
            return Mesh::default();
        };
        let n = (rect.width() * ppp).round().max(0.0) as usize;
        self.cols.clear();
        self.cols.resize(n, (0.0, 0.0));
        let frame = |t: f64| (t * self.rate).max(0.0) as u64;
        py.columns(frame(view.start()), frame(view.end()), n, &mut self.cols);
        bars(rect, &self.cols, ppp, color)
    }

    /// The detail waveform's bars over `rect` (also used by the frame-time check).
    pub fn detail_mesh(&mut self, rect: Rect, ppp: f32, color: Color32) -> Mesh {
        let vp = self.viewport;
        self.column_mesh(&vp, rect, ppp, color)
    }

    /// The whole song as a strip, with the active loop, the playhead and the box that
    /// shows the detail view's extent.
    pub fn show_overview(&mut self, ui: &mut egui::Ui, rect: Rect, t: &Tokens) {
        let ppp = ui.pixels_per_point();
        let whole = Viewport::new(self.duration(), rect.width());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, t.bg);
        let mesh = self.column_mesh(&whole, rect, ppp, t.text_dim);
        p.add(Shape::mesh(mesh));
        let x = |s: f64| rect.left() + whole.x_at(s);
        if let Some((a, b)) = self.loop_ab {
            p.rect_filled(
                Rect::from_x_y_ranges(x(a)..=x(b), rect.y_range()),
                0.0,
                alpha(t.accent, 70),
            );
        }
        let d = Rect::from_x_y_ranges(
            x(self.viewport.start())..=x(self.viewport.end()),
            rect.y_range(),
        );
        p.rect_stroke(
            d.shrink(1.0),
            0.0,
            Stroke::new(2.0, t.accent),
            egui::StrokeKind::Inside,
        );
        let xp = x(self.playhead);
        p.line_segment(
            [pos2(xp, rect.top()), pos2(xp, rect.bottom())],
            Stroke::new(1.0, t.text),
        );
    }

    /// The detail waveform: bars, tempo grid, pre-roll, loop with A/B flags, playhead.
    /// Wheel scrolls; Ctrl+wheel and pinch zoom around the pointer. Follow is paused while
    /// the user scrolls or zooms and resumes on play ([`Viewport::on_play`]).
    pub fn show_detail(&mut self, ui: &mut egui::Ui, rect: Rect, t: &Tokens) -> egui::Response {
        let resp = ui.allocate_rect(rect, Sense::hover());
        self.viewport.set_width(rect.width());
        if resp.hovered() {
            let (scroll, zoom, ctrl, ptr) = ui.input(|i| {
                (
                    i.smooth_scroll_delta,
                    i.zoom_delta(),
                    i.modifiers.ctrl || i.modifiers.command,
                    i.pointer.hover_pos(),
                )
            });
            if zoom != 1.0 {
                let x = ptr.map_or(rect.width() / 2.0, |p| p.x - rect.left());
                self.viewport.zoom_at(x, 1.0 / f64::from(zoom));
                // Keep the pointer's time fixed: follow would re-pin the playhead at once.
                self.viewport.pause_follow();
            }
            if !ctrl && (scroll.x != 0.0 || scroll.y != 0.0) {
                self.viewport.pan_px(-(scroll.x + scroll.y));
                self.viewport.pause_follow();
            }
        }
        self.viewport.follow_playhead(self.playhead);
        let vp = self.viewport;
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, t.bg);
        let x = |s: f64| rect.left() + vp.x_at(s);
        for &g in &self.grid {
            let xg = x(g);
            p.line_segment(
                [pos2(xg, rect.top()), pos2(xg, rect.bottom())],
                Stroke::new(1.0, alpha(t.text_dim, 90)),
            );
        }
        if let Some((a, b)) = self.loop_ab {
            let (xa, xb) = (x(a), x(b));
            if self.pre_roll > 0.0 {
                p.rect_filled(
                    Rect::from_x_y_ranges(x(a - self.pre_roll)..=xa, rect.y_range()),
                    0.0,
                    alpha(t.text_dim, 50),
                );
            }
            p.rect_filled(
                Rect::from_x_y_ranges(xa..=xb, rect.y_range()),
                0.0,
                alpha(t.accent, 45),
            );
        }
        let ppp = ui.pixels_per_point();
        let mesh = self.column_mesh(&vp, rect, ppp, t.text_dim);
        p.add(Shape::mesh(mesh));
        if let Some((a, b)) = self.loop_ab {
            flag(&p, pos2(x(a), rect.top()), "A", false, t);
            flag(&p, pos2(x(b), rect.top()), "B", true, t);
        }
        let xp = x(self.playhead);
        p.line_segment(
            [pos2(xp, rect.top()), pos2(xp, rect.bottom())],
            Stroke::new(2.0, t.text),
        );
        resp
    }
}

/// A line plus a labelled tab. A hangs to the right of its line, B to the left: the
/// loop is never shown by colour alone.
fn flag(p: &egui::Painter, top: Pos2, label: &str, left: bool, t: &Tokens) {
    let size = vec2(18.0, 18.0);
    p.line_segment(
        [top, pos2(top.x, p.clip_rect().bottom())],
        Stroke::new(2.0, t.accent),
    );
    let tab = if left {
        Rect::from_min_size(top - vec2(size.x, 0.0), size)
    } else {
        Rect::from_min_size(top, size)
    };
    p.rect_filled(tab, 2.0, t.accent);
    p.text(
        tab.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.0),
        t.on_accent,
    );
}
