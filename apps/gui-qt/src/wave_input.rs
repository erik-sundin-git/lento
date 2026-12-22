// SPDX-License-Identifier: GPL-3.0-or-later
//! Pointer gestures on the detail waveform (SPEC-GUI-002, SPEC-GUI-010): the plain-Rust state
//! machine behind `WaveModel`'s `press`/`drag`/`release`/`doubleClick`. It only classifies
//! (which edge is grabbed, did the pointer move, where does the loop go) and returns an [`Out`];
//! the loop itself is edited by `lento_control` (`View::drag_loop`, `drag_flag`, `extend_loop`,
//! `edit_region`) through `PlayerModel`, so QML only forwards.
//!
//! All positions are logical pixels of the item, so the device pixel ratio does not matter here.

use lento_control::Viewport;
use lento_control::mouse::extended_region;

/// A flag's line is grabbed within this many logical px on either side (a 16 px band).
pub const GRAB_PX: f32 = 8.0;
/// A flag's tab at the top is this many logical px square (A's hangs right, B's left).
pub const TAB_PX: f32 = 24.0;
/// The pointer must move this far from the press before it is a drag, not a click.
pub const DRAG_PX: f32 = 3.0;

/// A marker's diamond is grabbed within this many logical px of its line, in the bottom strip.
pub const MARKER_GRAB_PX: f32 = 8.0;
/// The bottom strip of the detail view in which markers are grabbed.
pub const MARKER_STRIP_PX: f32 = 26.0;

/// A session marker as the waveform shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct MarkerFlag {
    pub id: String,
    pub label: String,
    pub t: f64,
}

/// Modifier keys held at the press.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mods {
    pub shift: bool,
    pub alt: bool,
}

/// What a press needs to know about the view.
#[derive(Debug, Clone, Copy)]
pub struct Ctx<'a> {
    pub vp: &'a Viewport,
    pub loop_ab: Option<(f64, f64)>,
    pub markers: &'a [MarkerFlag],
    /// Height of the detail view (logical px); markers sit in its bottom strip.
    pub height: f32,
}

/// What the view should do about a gesture step.
#[derive(Debug, Clone, PartialEq)]
pub enum Out {
    None,
    /// Click: seek (seconds).
    Seek(f64),
    /// Live preview of the loop being drawn, moved or extended. Shown by the view only; the
    /// engine and the player's loop stay as they were until the release.
    Preview {
        a: f64,
        b: f64,
    },
    /// Released after a flag drag: move the flag to `t` (`View::drag_flag`; keeps looping on
    /// or off).
    Flag {
        is_a: bool,
        t: f64,
        free: bool,
    },
    /// Released after a drag: a new loop, play from A (`View::drag_loop`).
    NewLoop {
        from: f64,
        to: f64,
        free: bool,
    },
    /// Released after a shift drag (`View::extend_loop`).
    Extend {
        to: f64,
        free: bool,
    },
    /// Double-click inside the loop.
    ToggleLoop,
    /// Alt+drag: scroll the view by this many logical px of pointer travel.
    Pan(f32),
    /// A marker being dragged: show it at `t` (nothing is saved yet).
    MarkerPreview {
        id: String,
        t: f64,
    },
    /// Released after a marker drag: move it (`View::move_marker_id`).
    MarkerMove {
        id: String,
        t: f64,
    },
    /// Double-click on a marker: ask for a new name.
    MarkerRename(String),
}

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    New,
    Extend,
    Flag(bool),
    Pan,
    /// A marker's id and time at the press.
    Marker(String, f64),
}

#[derive(Debug, Clone)]
struct Drag {
    kind: Kind,
    /// Time and x of the press.
    t0: f64,
    x0: f32,
    /// Where the last pan step ended.
    last_x: f32,
    moved: bool,
    base: Option<(f64, f64)>,
}

/// The gesture in progress, if any.
#[derive(Debug, Default)]
pub struct Input {
    drag: Option<Drag>,
}

/// The flag under `(x, y)`: `Some(true)` is A. The line band or the tab at the top counts.
pub fn flag_at(vp: &Viewport, loop_ab: Option<(f64, f64)>, x: f32, y: f32) -> Option<bool> {
    let (a, b) = loop_ab?;
    let (xa, xb) = (vp.x_at(a), vp.x_at(b));
    let (da, db) = ((xa - x).abs(), (xb - x).abs());
    if da.min(db) <= GRAB_PX {
        return Some(da <= db);
    }
    let in_tab = |x0: f32| (x0..=x0 + TAB_PX).contains(&x) && (0.0..=TAB_PX).contains(&y);
    if in_tab(xa) {
        Some(true)
    } else if in_tab(xb - TAB_PX) {
        Some(false)
    } else {
        None
    }
}

/// The marker whose diamond is under `(x, y)`: in the bottom strip, within 8 px of its line;
/// the nearest wins.
pub fn marker_at<'a>(
    vp: &Viewport,
    markers: &'a [MarkerFlag],
    height: f32,
    x: f32,
    y: f32,
) -> Option<&'a MarkerFlag> {
    if y < height - MARKER_STRIP_PX {
        return None;
    }
    markers
        .iter()
        .map(|m| (m, (vp.x_at(m.t) - x).abs()))
        .filter(|(_, d)| *d <= MARKER_GRAB_PX)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(m, _)| m)
}

fn clamp(vp: &Viewport, t: f64) -> f64 {
    t.clamp(0.0, vp.duration().max(0.0))
}

impl Input {
    /// Forget the gesture in progress (a double-click replaces the second press).
    pub fn cancel(&mut self) {
        self.drag = None;
    }

    pub fn active(&self) -> bool {
        self.drag.is_some()
    }

    /// Button down at `(x, y)`. Alt pans; a marker's diamond wins over a flag, a flag over
    /// everything else; Shift with a loop extends it; else a new loop or a click.
    pub fn press(&mut self, c: &Ctx, x: f32, y: f32, mods: Mods) {
        let vp = c.vp;
        if vp.duration() <= 0.0 {
            return;
        }
        let kind = if mods.alt {
            Kind::Pan
        } else if let Some(m) = marker_at(vp, c.markers, c.height, x, y) {
            Kind::Marker(m.id.clone(), m.t)
        } else {
            match flag_at(vp, c.loop_ab, x, y) {
                Some(is_a) => Kind::Flag(is_a),
                None if mods.shift && c.loop_ab.is_some() => Kind::Extend,
                None => Kind::New,
            }
        };
        self.drag = Some(Drag {
            kind,
            t0: clamp(vp, vp.time_at(x)),
            x0: x,
            last_x: x,
            moved: false,
            base: c.loop_ab,
        });
    }

    /// Pointer moved with the button down (`free`: Ctrl, no snapping).
    pub fn drag(&mut self, vp: &Viewport, x: f32) -> Out {
        let Some(d) = self.drag.as_mut() else {
            return Out::None;
        };
        if !d.moved && (x - d.x0).abs() < DRAG_PX {
            return Out::None;
        }
        d.moved = true;
        let t = clamp(vp, vp.time_at(x));
        match (d.kind.clone(), d.base) {
            (Kind::Pan, _) => {
                let dx = x - d.last_x;
                d.last_x = x;
                Out::Pan(dx)
            }
            (Kind::Marker(id, _), _) => Out::MarkerPreview { id, t },
            (Kind::Flag(is_a), Some((a, b))) => {
                // From the loop as it was at the press, so moves do not compound.
                let o = if is_a { b } else { a };
                Out::Preview {
                    a: t.min(o),
                    b: t.max(o),
                }
            }
            (Kind::Extend, Some(b)) => {
                let (a, b) = extended_region(b, t);
                Out::Preview { a, b }
            }
            _ => Out::Preview {
                a: d.t0.min(t),
                b: d.t0.max(t),
            },
        }
    }

    /// Button up.
    pub fn release(&mut self, vp: &Viewport, x: f32, free: bool) -> Out {
        let Some(d) = self.drag.take() else {
            return Out::None;
        };
        let t = clamp(vp, vp.time_at(x));
        match (d.moved, d.kind) {
            (_, Kind::Pan) | (false, Kind::Flag(_)) => Out::None,
            (false, Kind::Marker(_, mt)) => Out::Seek(mt),
            (true, Kind::Marker(id, _)) => Out::MarkerMove { id, t },
            (false, _) => Out::Seek(d.t0),
            (true, Kind::Flag(is_a)) => Out::Flag { is_a, t, free },
            (true, Kind::Extend) => Out::Extend { to: t, free },
            (true, Kind::New) => Out::NewLoop {
                from: d.t0,
                to: t,
                free,
            },
        }
    }

    /// Double-click at `x`: toggles looping only when the (second) press was a plain,
    /// unmoved press inside the loop: not on a flag, not with Shift. Ends the gesture.
    pub fn double_click(&mut self, vp: &Viewport, loop_ab: Option<(f64, f64)>, x: f32) -> Out {
        let d = self.drag.take();
        if let Some(Drag {
            kind: Kind::Marker(id, _),
            moved: false,
            ..
        }) = d
        {
            return Out::MarkerRename(id);
        }
        let plain = d.is_some_and(|d| d.kind == Kind::New && !d.moved);
        let t = vp.time_at(x);
        match loop_ab {
            Some((a, b)) if plain && (a..=b).contains(&t) => Out::ToggleLoop,
            _ => Out::None,
        }
    }
}

/// Wheel at `x`: Ctrl zooms around the pointer (up zooms in); otherwise it scrolls (60 px a
/// notch, up or left is earlier), SPEC-GUI-002 AC3. Follow pauses until play.
pub fn wheel(vp: &mut Viewport, x: f32, dx: f64, dy: f64, ctrl: bool) {
    if ctrl {
        if dy != 0.0 {
            vp.zoom_at(x, 0.85_f64.powf(dy / 120.0));
        }
    } else {
        vp.pan_px((-(dx + dy) / 120.0 * 60.0) as f32);
    }
    vp.pause_follow();
}
