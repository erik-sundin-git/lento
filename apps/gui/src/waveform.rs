// SPDX-License-Identifier: GPL-3.0-or-later
//! The overview strip and the detail waveform (SPEC-GUI-001, SPEC-GUI-002, ADR 0004).
//!
//! Bars are one `egui::Mesh` (one quad per physical pixel) built from `PeakPyramid::columns`.
//! The pyramid's finest level is 64 frames; below that the bars are blocky until M3-05 gives
//! the GUI the song PCM for the raw path. Loop, pre-roll and grid come in as plain inputs.

use std::sync::Arc;

use egui::{Align2, Color32, FontId, Mesh, Pos2, Rect, Sense, Shape, Stroke, pos2, vec2};
use lento_control::Viewport;
use lento_engine::PeakPyramid;

use crate::theme::Tokens;

/// Pointer travel (points) under which a release is a click (SPEC-GUI-010 AC2).
const CLICK_PX: f32 = 3.0;
/// How close (points) the pointer must be to a flag's line to grab it.
const FLAG_GRAB_PX: f32 = 6.0;
/// A marker's diamond is grabbed within this many points of its line, in the bottom strip.
const MARKER_GRAB_PX: f32 = 8.0;
const MARKER_STRIP_PX: f32 = 26.0;
/// The A/B flag tab is this many points square.
const FLAG_TAB_PX: f32 = 18.0;

/// What a pointer gesture on the waveform asks for. Times are seconds of the song; `free`
/// is Ctrl held (no grid snapping). The app applies it through `control::View`.
#[derive(Debug, Clone, PartialEq)]
pub enum Gesture {
    Click(f64),
    NewLoop {
        from: f64,
        to: f64,
        free: bool,
    },
    Flag {
        is_a: bool,
        to: f64,
        free: bool,
    },
    Extend {
        to: f64,
        free: bool,
    },
    /// A marker was dragged to `to` (SPEC-GUI-013 AC1).
    MarkerMove {
        id: String,
        to: f64,
    },
    /// Double-click inside the loop region: switch the loop on or off (the app maps it to
    /// `Action::ToggleLoop`).
    ToggleLoop,
    /// Double-click on a marker: ask for a new label.
    MarkerRename(String),
    /// Context menu: delete.
    MarkerDelete(String),
    /// Overview click inside a saved loop: recall it (SPEC-GUI-013 AC2).
    RecallLoop(String),
}

/// A marker as drawn: session id, time in seconds, label.
#[derive(Debug, Clone, PartialEq)]
pub struct MarkerFlag {
    pub id: String,
    pub t: f64,
    pub label: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    New,
    Flag(bool),
    Extend,
    Pan,
    /// The marker named in `WaveView::grab`.
    Marker,
}

/// A drag in progress: where and when it began, and the loop as it was.
#[derive(Debug, Clone, Copy)]
struct Drag {
    kind: Kind,
    x0: f32,
    /// The last pointer x seen, for a release outside the window.
    x: f32,
    t0: f64,
    base: Option<(f64, f64)>,
}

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
    /// The loop is switched on; when off it is drawn dim.
    pub looping: bool,
    /// Pre-roll length in seconds, shown before A.
    pub pre_roll: f64,
    /// Tempo grid lines in seconds.
    pub grid: Vec<f64>,
    cols: Vec<(f32, f32)>,
    drag: Option<Drag>,
    /// Where the button went down on the overview.
    press: Option<Pos2>,
    gesture: Option<Gesture>,
    /// Markers to draw, in time order.
    pub markers: Vec<MarkerFlag>,
    /// Saved loops as (id, a, b) in seconds, for overview clicks.
    pub named_loops: Vec<(String, f64, f64)>,
    /// The id of the marker being dragged.
    grab: Option<String>,
    /// Where the two views were last drawn (screen points), for hit tests in tests.
    pub overview_rect: Rect,
    pub detail_rect: Rect,
}

impl Default for WaveView {
    fn default() -> Self {
        Self {
            pyramid: None,
            rate: 44_100.0,
            viewport: Viewport::new(0.0, 1.0),
            playhead: 0.0,
            loop_ab: None,
            looping: true,
            pre_roll: 0.0,
            grid: Vec::new(),
            cols: Vec::new(),
            drag: None,
            press: None,
            gesture: None,
            markers: Vec::new(),
            named_loops: Vec::new(),
            grab: None,
            overview_rect: Rect::NOTHING,
            detail_rect: Rect::NOTHING,
        }
    }
}

fn alpha(c: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), a)
}

/// True when another layer (popup, menu, window) is on top of `p`, so a press there is not
/// the waveform's.
fn covered(ui: &egui::Ui, p: egui::Pos2) -> bool {
    ui.ctx().layer_id_at(p).is_some_and(|l| l != ui.layer_id())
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

    /// A pointer drag is in progress (the app repaints continuously).
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// The gesture completed this frame, if any.
    pub fn take_gesture(&mut self) -> Option<Gesture> {
        self.gesture.take()
    }

    /// Replaces the markers from the session. A marker being dragged keeps its preview time.
    pub fn set_markers(&mut self, from: impl Iterator<Item = MarkerFlag>) {
        let held = self
            .grab
            .as_ref()
            .and_then(|g| self.markers.iter().find(|m| &m.id == g))
            .map(|m| (m.id.clone(), m.t));
        self.markers.clear();
        self.markers.extend(from);
        if let Some((id, t)) = held
            && let Some(m) = self.markers.iter_mut().find(|m| m.id == id)
        {
            m.t = t;
        }
    }

    /// The marker whose diamond is under `p` (detail view, points from its top left).
    fn marker_at(&self, p: egui::Vec2, height: f32) -> Option<&MarkerFlag> {
        if p.y < height - MARKER_STRIP_PX {
            return None;
        }
        self.markers
            .iter()
            .map(|m| (m, (self.viewport.x_at(m.t) - p.x).abs()))
            .filter(|(_, d)| *d <= MARKER_GRAB_PX)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(m, _)| m)
    }

    /// The flag under `p` (points from the top left of the detail view): `true` is A. The
    /// line band or the 18x18 tab at the top counts (A's tab hangs right, B's left).
    fn flag_at(&self, p: egui::Vec2) -> Option<bool> {
        let (a, b) = self.loop_ab?;
        let (xa, xb) = (self.viewport.x_at(a), self.viewport.x_at(b));
        let (da, db) = ((xa - p.x).abs(), (xb - p.x).abs());
        if da.min(db) <= FLAG_GRAB_PX {
            return Some(da <= db);
        }
        let in_tab =
            |x0: f32| (x0..=x0 + FLAG_TAB_PX).contains(&p.x) && (0.0..=FLAG_TAB_PX).contains(&p.y);
        if in_tab(xa) {
            Some(true)
        } else if in_tab(xb - FLAG_TAB_PX) {
            Some(false)
        } else {
            None
        }
    }

    /// The colour of the loop: the accent while it is on (or being drawn), dim when off.
    pub fn loop_color(&self, t: &Tokens) -> Color32 {
        let drawing = self
            .drag
            .is_some_and(|d| matches!(d.kind, Kind::New | Kind::Extend));
        if self.looping || drawing {
            t.accent
        } else {
            t.text_dim
        }
    }

    /// Pointer input on the detail view: press, drag (with a live preview of the loop),
    /// release. The press position is the pointer's press origin, not where egui decided
    /// a drag began, so the loop starts exactly where the button went down.
    fn detail_input(&mut self, ui: &egui::Ui, rect: Rect) {
        let (pressed, down, pos, origin, mods, delta, double) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.latest_pos(),
                i.pointer.press_origin(),
                i.modifiers,
                i.pointer.delta().x,
                i.pointer
                    .button_double_clicked(egui::PointerButton::Primary),
            )
        });
        let free = mods.ctrl || mods.command;
        if self.drag.is_none()
            && pressed
            && let Some(o) = origin.filter(|o| rect.contains(*o) && !covered(ui, *o))
        {
            let x0 = o.x - rect.left();
            let hit = self
                .marker_at(o - rect.min, rect.height())
                .map(|m| m.id.clone());
            let kind = if mods.alt {
                Kind::Pan
            } else if hit.is_some() {
                self.grab = hit;
                Kind::Marker
            } else if let Some(is_a) = self.flag_at(o - rect.min) {
                Kind::Flag(is_a)
            } else if mods.shift && self.loop_ab.is_some() {
                Kind::Extend
            } else {
                Kind::New
            };
            let t0 = self.viewport.time_at(x0);
            self.drag = Some(Drag {
                kind,
                x0,
                x: x0,
                t0,
                base: self.loop_ab,
            });
        }
        let hover = pos.filter(|p| rect.contains(*p));
        let Some(d) = self.drag else {
            if hover.is_some_and(|p| {
                self.flag_at(p - rect.min).is_some()
                    || self.marker_at(p - rect.min, rect.height()).is_some()
            }) {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            return;
        };
        let x = pos.map_or(d.x, |p| p.x - rect.left());
        if let Some(live) = self.drag.as_mut() {
            live.x = x;
        }
        let t = self.viewport.time_at(x);
        let moved = (x - d.x0).abs() >= CLICK_PX;
        let done = !down;
        match d.kind {
            Kind::Marker => {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                let to = t.clamp(0.0, self.duration());
                if moved
                    && let Some(m) = self
                        .markers
                        .iter_mut()
                        .find(|m| Some(&m.id) == self.grab.as_ref())
                {
                    m.t = to;
                }
                if done
                    && moved
                    && let Some(id) = self.grab.clone()
                {
                    self.gesture = Some(Gesture::MarkerMove { id, to });
                }
            }
            Kind::Pan => {
                self.viewport.pan_px(-delta);
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
            }
            Kind::Flag(is_a) => {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                if let (true, Some((a, b))) = (moved, d.base) {
                    let o = if is_a { b } else { a };
                    self.loop_ab = Some((t.min(o), t.max(o)));
                }
                if done && moved {
                    self.gesture = Some(Gesture::Flag { is_a, to: t, free });
                }
            }
            Kind::Extend | Kind::New => {
                if moved {
                    self.loop_ab = match (d.kind, d.base) {
                        (Kind::Extend, Some(b)) => {
                            Some(lento_control::mouse::extended_region(b, t))
                        }
                        _ => Some((d.t0.min(t), d.t0.max(t))),
                    };
                }
                let in_loop = self.loop_ab.is_some_and(|(a, b)| (a..=b).contains(&d.t0));
                if done {
                    self.gesture = Some(match (moved, d.kind) {
                        (false, Kind::New) if double && in_loop => Gesture::ToggleLoop,
                        (false, _) => Gesture::Click(d.t0), // the press, not the drift
                        (true, Kind::Extend) => Gesture::Extend { to: t, free },
                        (true, _) => Gesture::NewLoop {
                            from: d.t0,
                            to: t,
                            free,
                        },
                    });
                }
            }
        }
        self.viewport.pause_follow();
        if done {
            self.drag = None;
            self.grab = None;
            if self.gesture.is_none() {
                self.loop_ab = d.base; // a cancelled drag leaves the loop as it was
            }
        }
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
        ui.allocate_rect(rect, Sense::click());
        self.overview_rect = rect;
        let (down, up, pos, origin) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_released(),
                i.pointer.latest_pos(),
                i.pointer.press_origin(),
            )
        });
        if down {
            self.press = origin
                .or(pos)
                .filter(|o| rect.contains(*o) && !covered(ui, *o));
        }
        if up
            && let (Some(o), Some(q)) = (self.press.take(), pos)
            && (q.x - o.x).abs() < CLICK_PX
        {
            let x = q.x - rect.left();
            let near = self
                .markers
                .iter()
                .map(|m| (m.t, (whole.x_at(m.t) - x).abs()))
                .filter(|(_, d)| *d <= MARKER_GRAB_PX)
                .min_by(|a, b| a.1.total_cmp(&b.1));
            // A click on a marker seeks to the marker itself (SPEC-GUI-013 AC2).
            let t = whole.time_at(x);
            // Else a click inside a saved loop recalls it (the innermost when they nest).
            let named = self
                .named_loops
                .iter()
                .filter(|(_, a, b)| (*a..=*b).contains(&t))
                .min_by(|p, q| (p.2 - p.1).total_cmp(&(q.2 - q.1)));
            self.gesture = Some(match (near, named) {
                (None, Some((id, ..))) => Gesture::RecallLoop(id.clone()),
                (n, _) => Gesture::Click(n.map_or(t, |n| n.0)),
            });
        }
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, t.bg);
        let mesh = self.column_mesh(&whole, rect, ppp, t.text_dim);
        p.add(Shape::mesh(mesh));
        let x = |s: f64| rect.left() + whole.x_at(s);
        if let Some((a, b)) = self.loop_ab {
            p.rect_filled(
                Rect::from_x_y_ranges(x(a)..=x(b), rect.y_range()),
                0.0,
                alpha(self.loop_color(t), 70),
            );
        }
        for m in &self.markers {
            marker_mark(&p, pos2(x(m.t), rect.bottom() - 7.0), 4.0, t);
        }
        let mut next_free = f32::MIN;
        for m in &self.markers {
            let xm = x(m.t) + 6.0;
            if xm >= next_free {
                let g = p.text(
                    pos2(xm, rect.top() + 2.0),
                    Align2::LEFT_TOP,
                    &m.label,
                    FontId::proportional(10.0),
                    t.text,
                );
                next_free = g.right() + 4.0;
            }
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

    /// Diamond flags with labels along the bottom of the detail view; each has a hit box for
    /// the double-click (rename) and the context menu (delete).
    fn show_markers(&mut self, ui: &mut egui::Ui, rect: Rect, t: &Tokens) {
        let p = ui.painter_at(rect);
        let mut out = None;
        for m in &self.markers {
            let x = rect.left() + self.viewport.x_at(m.t);
            if x < rect.left() - 200.0 || x > rect.right() + 8.0 {
                continue;
            }
            p.line_segment(
                [pos2(x, rect.top()), pos2(x, rect.bottom())],
                Stroke::new(1.0, alpha(t.text, 110)),
            );
            marker_mark(&p, pos2(x, rect.bottom() - 13.0), 6.0, t);
            p.text(
                pos2(x + 9.0, rect.bottom() - 13.0),
                Align2::LEFT_CENTER,
                &m.label,
                FontId::proportional(12.0),
                t.text,
            );
            let hit = Rect::from_min_max(
                pos2(x - MARKER_GRAB_PX, rect.bottom() - MARKER_STRIP_PX),
                pos2(x + MARKER_GRAB_PX, rect.bottom()),
            );
            let r = ui.interact(
                hit,
                ui.make_persistent_id(("marker", &m.id)),
                Sense::click(),
            );
            r.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Button,
                    true,
                    tr!("transport-marker-a11y", "label" => m.label),
                )
            });
            if r.double_clicked() {
                out = Some(Gesture::MarkerRename(m.id.clone()));
            }
            r.context_menu(|ui| {
                if ui.button(tr!("loops-rename")).clicked() {
                    out = Some(Gesture::MarkerRename(m.id.clone()));
                    ui.close();
                }
                if ui.button(tr!("loops-marker-delete")).clicked() {
                    out = Some(Gesture::MarkerDelete(m.id.clone()));
                    ui.close();
                }
            });
        }
        if out.is_some() {
            self.gesture = out;
        }
    }

    /// The detail waveform: bars, tempo grid, pre-roll, loop with A/B flags, playhead.
    /// Wheel scrolls; Ctrl+wheel and pinch zoom around the pointer. Follow is paused while
    /// the user scrolls or zooms and resumes on play ([`Viewport::on_play`]).
    pub fn show_detail(&mut self, ui: &mut egui::Ui, rect: Rect, t: &Tokens) -> egui::Response {
        let resp = ui.allocate_rect(rect, Sense::click_and_drag());
        let dur = self.duration();
        let pos = format!(
            "{} of {}",
            crate::transport::fmt_clock(self.playhead),
            crate::transport::fmt_clock(dur)
        );
        resp.widget_info(|| time_info(&tr!("transport-waveform"), self.playhead, pos.clone()));
        self.viewport.set_width(rect.width());
        self.detail_rect = rect;
        self.detail_input(ui, rect);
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
                alpha(self.loop_color(t), 45),
            );
        }
        let ppp = ui.pixels_per_point();
        let mesh = self.column_mesh(&vp, rect, ppp, t.text_dim);
        p.add(Shape::mesh(mesh));
        if let Some((a, b)) = self.loop_ab {
            let c = self.loop_color(t);
            flag(&p, pos2(x(a), rect.top()), "A", false, (c, t));
            flag(&p, pos2(x(b), rect.top()), "B", true, (c, t));
        }
        let xp = x(self.playhead);
        p.line_segment(
            [pos2(xp, rect.top()), pos2(xp, rect.bottom())],
            Stroke::new(2.0, t.text),
        );
        self.show_markers(ui, rect, t);
        self.a11y_handles(ui, rect);
        resp
    }

    /// Screen-reader nodes for the playhead and the loop's A and B handles (no loop: none).
    /// They sense nothing, so mouse input is unchanged.
    fn a11y_handles(&self, ui: &egui::Ui, rect: Rect) {
        let vp = self.viewport;
        let node = |name: &str, secs: f64| {
            let x = (rect.left() + vp.x_at(secs)).clamp(rect.left(), rect.right());
            let r = Rect::from_x_y_ranges(x - 6.0..=x + 6.0, rect.y_range()).intersect(rect);
            let text = crate::transport::fmt_clock(secs);
            let id = ui.scope_id().with(("a11y", name));
            ui.interact(r, id, Sense::focusable_noninteractive())
                .widget_info(|| time_info(name, secs, text.clone()));
        };
        node(&tr!("transport-playhead"), self.playhead);
        if let Some((a, b)) = self.loop_ab {
            node(&tr!("transport-loop-a"), a);
            node(&tr!("transport-loop-b"), b);
        }
    }
}

/// A slider-like accessibility node whose value is read as `text`.
fn time_info(name: &str, secs: f64, text: String) -> egui::WidgetInfo {
    let mut i = egui::WidgetInfo::slider(true, secs, name);
    i.current_text_value = Some(text);
    i
}

/// A line plus a labelled tab. A hangs to the right of its line, B to the left: the
/// loop is never shown by colour alone.
fn flag(p: &egui::Painter, top: Pos2, label: &str, left: bool, (c, t): (Color32, &Tokens)) {
    let size = vec2(FLAG_TAB_PX, FLAG_TAB_PX);
    p.line_segment(
        [top, pos2(top.x, p.clip_rect().bottom())],
        Stroke::new(2.0, c),
    );
    let tab = if left {
        Rect::from_min_size(top - vec2(size.x, 0.0), size)
    } else {
        Rect::from_min_size(top, size)
    };
    p.rect_filled(tab, 2.0, c);
    p.text(
        tab.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.0),
        if c == t.accent { t.on_accent } else { t.bg },
    );
}

/// A diamond of radius `r`, filled and outlined so it reads on any bars.
fn marker_mark(p: &egui::Painter, c: Pos2, r: f32, t: &Tokens) {
    p.add(Shape::convex_polygon(
        vec![
            c + vec2(0.0, -r),
            c + vec2(r, 0.0),
            c + vec2(0.0, r),
            c + vec2(-r, 0.0),
        ],
        t.text,
        Stroke::new(1.0, t.bg),
    ));
}
