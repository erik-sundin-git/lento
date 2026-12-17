// SPDX-License-Identifier: GPL-3.0-or-later
//! The shared value-control widget (SPEC-GUI-011) and the practice row (SPEC-GUI-001 region 5):
//! speed dial on a log scale, pitch semitones and cents, BPM field and Tap.
//!
//! One widget, `field`, serves them all: drag, wheel, arrow keys when focused, the minus and
//! plus buttons, double-click to reset and typed entry (click the number). A value that
//! differs from its default shows an accent ring and a text badge. The widget only reports
//! `Gesture`s; the practice row turns them into `control::Action`s, so every change goes
//! through `plan` and `View` (optimistic) like any key.

use lento_control::actions::commit;
use lento_control::{Action, Prompt, PromptKind, View};
use lento_control::{Pitch, Speed};
use lento_engine::Engine;

use crate::theme::{MIN_CONTROL, Tokens};
use crate::transport::{dispatch, send_all};

/// The speed scale is logarithmic and symmetric about 100%: 20% and 500% are its two ends, so
/// 100% is in the middle and 50% and 200% are equally far from it (SPEC-PLAY-020 AC5). Speeds
/// clamp to 20–200% (AC1), so the top ~28% of the dial is never reached.
const SPAN: f64 = 5.0;
/// Pointer travel for the whole scale (points).
const DRAG_PX: f64 = 300.0;
/// A second click within this time of the first resets the value.
const DOUBLE_CLICK_SECS: f64 = 0.4;

/// Position of a speed on the dial, 0..=1 (100% is 0.5).
pub fn speed_to_unit(percent: f64) -> f64 {
    0.5 + (percent / 100.0).ln() / (2.0 * SPAN.ln())
}

/// The speed in percent at a dial position (inverse of `speed_to_unit`).
pub fn unit_to_speed(unit: f64) -> f64 {
    100.0 * ((unit - 0.5) * 2.0 * SPAN.ln()).exp()
}

/// The speed (percent, unrounded) after dragging `px` points from `percent`.
pub fn speed_after_drag(percent: f64, px: f64) -> f64 {
    unit_to_speed(speed_to_unit(percent) + px / DRAG_PX)
}

/// Typed speed (`75`, `75%`, `0.75`, `0.75x`) as the step from `cur` percent, with a message
/// when it was clamped or is not a number.
pub fn speed_typed(cur: f64, text: &str) -> (Option<f64>, Option<String>) {
    match Speed::parse(text) {
        Ok(c) => (
            Some(c.value.percent() - cur),
            c.warning.map(|w| crate::errtext::range_warning(&w)),
        ),
        Err(e) => (None, Some(crate::errtext::parse_error(&e))),
    }
}

/// Typed pitch as the step in cents from `cur`. The semitone field takes a bare number as
/// semitones and keeps the cents; the cents field takes a bare number as cents.
pub fn pitch_typed(cur: Pitch, text: &str, cents_field: bool) -> (Option<i32>, Option<String>) {
    let t = text.trim();
    let bare = !t.contains(|c: char| c.is_ascii_alphabetic());
    let src = if bare && cents_field {
        format!("{t}c")
    } else {
        t.to_string()
    };
    match Pitch::parse(&src) {
        Ok(c) => {
            let p = c.value;
            let total = match (bare, cents_field) {
                (true, true) => cur.semitones() * 100 + p.total_cents(),
                (true, false) => p.semitones() * 100 + cur.cents(),
                _ => p.total_cents(),
            };
            let total = Pitch::from_cents(total);
            let msg = c
                .warning
                .or(total.warning)
                .map(|w| crate::errtext::range_warning(&w));
            (Some(total.value.total_cents() - cur.total_cents()), msg)
        }
        Err(e) => (None, Some(crate::errtext::parse_error(&e))),
    }
}

/// What the user did to a field.
#[derive(Debug, Clone, PartialEq)]
pub enum Gesture {
    /// Pointer travel in points since the last frame (right and up are positive).
    Drag(f32),
    /// A minus or plus button, an arrow key or a wheel notch; `fine` while Shift is held.
    Step { dir: i32, fine: bool },
    /// Double-click.
    Reset,
    /// Typed entry, confirmed with Enter.
    Typed(String),
}

/// One value control.
#[derive(Debug)]
pub struct Field<'a> {
    /// The control's name; its parts are labelled `<name> down`, `<name> up` and `<name> value`.
    pub name: &'a str,
    /// The value as shown.
    pub text: String,
    /// The value equals its default.
    pub is_default: bool,
    /// Shown next to the number when the value is not the default.
    pub badge: String,
    /// A dial position (0..=1) to draw next to the number.
    pub dial: Option<f64>,
}

fn dial(ui: &mut egui::Ui, name: &str, unit: f64, is_default: bool, t: &Tokens) -> egui::Response {
    let (rect, r) = ui.allocate_exact_size(
        egui::Vec2::splat(MIN_CONTROL),
        egui::Sense::click_and_drag(),
    );
    r.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Slider, true, tr!("value-dial", "name" => name))
    });
    let (c, rad) = (rect.center(), MIN_CONTROL / 2.0 - 4.0);
    let at = |u: f64, k: f32| {
        let a = ((u - 0.5) * 270.0).to_radians() as f32;
        c + egui::vec2(a.sin(), -a.cos()) * rad * k
    };
    let pts = |from: f64, to: f64| -> Vec<egui::Pos2> {
        (0..=24)
            .map(|i| at(from + (to - from) * f64::from(i) / 24.0, 1.0))
            .collect()
    };
    let p = ui.painter();
    p.add(egui::Shape::line(
        pts(0.0, 1.0),
        egui::Stroke::new(2.0, t.border),
    ));
    let unit = unit.clamp(0.0, 1.0);
    let color = if is_default { t.text_dim } else { t.accent };
    p.add(egui::Shape::line(
        pts(0.5, unit),
        egui::Stroke::new(3.0, color),
    ));
    p.circle_filled(at(unit, 1.0), 4.0, color);
    r
}

/// Draws the field and returns what the user did this frame.
pub fn field(ui: &mut egui::Ui, f: &Field, t: &Tokens) -> Vec<Gesture> {
    let mut out = Vec::new();
    let edit_id = ui.make_persistent_id((f.name, "edit"));
    let fresh_id = edit_id.with("fresh");
    let step_btn = |ui: &mut egui::Ui, text: &str, up: bool| {
        let b = egui::Button::new(text).min_size(egui::Vec2::splat(MIN_CONTROL));
        let r = ui.add(b);
        let label = if up {
            tr!("value-up", "name" => f.name)
        } else {
            tr!("value-down", "name" => f.name)
        };
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label.clone()));
        r
    };
    let shift = ui.input(|i| i.modifiers.shift);
    ui.horizontal(|ui| {
        if let Some(u) = f.dial {
            let r = dial(ui, f.name, u, f.is_default, t);
            if r.dragged() {
                let d = r.drag_delta();
                if d.x != d.y {
                    out.push(Gesture::Drag(d.x - d.y));
                }
            }
            // Two clicks within `DOUBLE_CLICK_SECS`, as on the number.
            if r.clicked() {
                let key = r.id.with("last_click");
                let now = ui.input(|i| i.time);
                let last = ui.data(|d| d.get_temp::<f64>(key)).unwrap_or(f64::MIN);
                if r.double_clicked() || now - last < DOUBLE_CLICK_SECS {
                    out.push(Gesture::Reset);
                    ui.data_mut(|d| d.remove_temp::<f64>(key));
                } else {
                    ui.data_mut(|d| d.insert_temp(key, now));
                }
            }
        }
        if step_btn(ui, "-", false).clicked() {
            out.push(Gesture::Step {
                dir: -1,
                fine: shift,
            });
        }
        let size = egui::vec2(96.0, MIN_CONTROL);
        let mut buf: Option<String> = ui.data(|d| d.get_temp(edit_id));
        if let Some(text) = buf.as_mut() {
            let te = ui.add_sized(
                size,
                egui::TextEdit::singleline(text)
                    .hint_text(f.text.as_str())
                    .align(egui::Align2::CENTER_CENTER),
            );
            if ui.data_mut(|d| d.remove_temp::<bool>(fresh_id)).is_some() {
                te.request_focus();
            }
            let enter = te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            // The first click opened the editor, so a second one soon after is a double-click.
            let started = ui
                .data(|d| d.get_temp::<f64>(fresh_id.with("t")))
                .unwrap_or(f64::MIN);
            let now = ui.input(|i| i.time);
            if te.double_clicked() || (te.clicked() && now - started < DOUBLE_CLICK_SECS) {
                out.push(Gesture::Reset);
                buf = None;
            } else if enter {
                out.push(Gesture::Typed(text.clone()));
                buf = None;
            } else if te.lost_focus() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                buf = None;
            }
            ui.data_mut(|d| match buf {
                Some(b) => {
                    d.insert_temp(edit_id, b);
                }
                None => {
                    d.remove_temp::<String>(edit_id);
                }
            });
        } else {
            let (rect, r) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
            let label = tr!("value-value", "name" => f.name);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label.clone()));
            let ring = if f.is_default {
                egui::Stroke::new(1.0, t.border)
            } else {
                egui::Stroke::new(2.5, t.accent)
            };
            let p = ui.painter();
            p.rect_stroke(rect, 6.0, ring, egui::StrokeKind::Inside);
            p.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                &f.text,
                egui::FontId::monospace(20.0),
                t.text,
            );
            if r.has_focus() {
                ui.memory_mut(|m| {
                    m.set_focus_lock_filter(
                        r.id,
                        egui::EventFilter {
                            horizontal_arrows: true,
                            vertical_arrows: true,
                            ..Default::default()
                        },
                    );
                });
                let keys = [
                    (egui::Key::ArrowUp, 1),
                    (egui::Key::ArrowRight, 1),
                    (egui::Key::ArrowDown, -1),
                    (egui::Key::ArrowLeft, -1),
                ];
                for (k, dir) in keys {
                    if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k)) {
                        out.push(Gesture::Step { dir, fine: false });
                    }
                    if ui.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, k)) {
                        out.push(Gesture::Step { dir, fine: true });
                    }
                }
            }
            if r.hovered() {
                // Consumed, so a scroll area around the field does not scroll too.
                let wheel: f32 = ui.input_mut(|i| {
                    let mut sum = 0.0;
                    i.events.retain(|e| match e {
                        egui::Event::MouseWheel { delta, .. } => {
                            sum += delta.y;
                            false
                        }
                        _ => true,
                    });
                    if sum != 0.0 {
                        i.smooth_scroll_delta = egui::Vec2::ZERO;
                    }
                    sum
                });
                if wheel != 0.0 {
                    let dir = if wheel > 0.0 { 1 } else { -1 };
                    out.push(Gesture::Step { dir, fine: shift });
                }
            }
            if r.dragged() {
                let d = r.drag_delta();
                if d.x != d.y {
                    out.push(Gesture::Drag(d.x - d.y));
                }
            }
            if r.double_clicked() {
                out.push(Gesture::Reset);
            } else if r.clicked() {
                let now = ui.input(|i| i.time);
                ui.data_mut(|d| {
                    d.insert_temp(edit_id, String::new());
                    d.insert_temp(fresh_id, true);
                    d.insert_temp(fresh_id.with("t"), now);
                });
            }
        }
        if step_btn(ui, "+", true).clicked() {
            out.push(Gesture::Step {
                dir: 1,
                fine: shift,
            });
        }
        if !f.is_default {
            ui.label(egui::RichText::new(&f.badge).small().color(t.accent));
        }
    });
    out
}

/// Whole steps of `per` points in an accumulated drag (kept in egui memory under `key`).
fn drag_steps(ui: &egui::Ui, key: &str, px: f32, per: f32) -> i32 {
    let id = ui.make_persistent_id((key, "drag"));
    let acc = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(0.0) + px;
    let n = (acc / per).trunc();
    ui.data_mut(|d| d.insert_temp(id, acc - n * per));
    n as i32
}

fn speed_step_size(fine: bool) -> f64 {
    if fine { 1.0 } else { 5.0 }
}

fn speed_field(ui: &mut egui::Ui, view: &mut View, engine: &Engine, t: &Tokens) {
    let cur = view.speed.percent();
    let speed_name = tr!("value-speed");
    let f = Field {
        name: &speed_name,
        text: format!("{cur:.1}%"),
        is_default: view.speed == Speed::NORMAL,
        badge: tr!("value-speed-badge"),
        dial: Some(speed_to_unit(cur)),
    };
    let mut acts = Vec::new();
    for g in field(ui, &f, t) {
        match g {
            Gesture::Drag(px) => {
                let to = Speed::from_percent(speed_after_drag(cur, f64::from(px))).value;
                if to.percent() != cur {
                    acts.push(Action::SpeedStep(to.percent() - cur));
                }
            }
            Gesture::Step { dir, fine } => {
                acts.push(Action::SpeedStep(f64::from(dir) * speed_step_size(fine)));
            }
            Gesture::Reset => acts.push(Action::SpeedReset),
            Gesture::Typed(text) => {
                let (step, msg) = speed_typed(view.speed.percent(), &text);
                acts.extend(step.filter(|d| *d != 0.0).map(Action::SpeedStep));
                if let Some(m) = msg {
                    view.msg = m;
                }
            }
        }
    }
    for p in [50.0, 75.0, 100.0] {
        let label = format!("{p:.0}%");
        let on = (view.speed.percent() - p).abs() < 0.05;
        let mut b = egui::Button::new(&label).min_size(egui::Vec2::splat(MIN_CONTROL));
        if on {
            b = b.fill(t.accent);
        }
        if ui.add(b).clicked() {
            acts.push(Action::SpeedStep(p - view.speed.percent()));
        }
    }
    for a in acts {
        dispatch(view, engine, a);
    }
}

fn pitch_field(ui: &mut egui::Ui, view: &mut View, engine: &Engine, t: &Tokens, cents: bool) {
    let cur = view.pitch;
    let (name, shown, step) = if cents {
        (tr!("value-cents"), format!("{:+} c", cur.cents()), 5)
    } else {
        (
            tr!("value-semitones"),
            format!("{:+} st", cur.semitones()),
            100,
        )
    };
    let part = if cents { cur.cents() } else { cur.semitones() };
    let f = Field {
        name: &name,
        text: shown,
        is_default: part == 0,
        badge: tr!("value-pitch-badge"),
        dial: None,
    };
    let mut acts = Vec::new();
    for g in field(ui, &f, t) {
        match g {
            Gesture::Drag(px) => {
                // 12 points per semitone, 3 per 5 cents.
                let n = drag_steps(ui, &name, px, if cents { 3.0 } else { 12.0 });
                if n != 0 {
                    acts.push(Action::PitchStep(n * step));
                }
            }
            Gesture::Step { dir, .. } => acts.push(Action::PitchStep(dir * step)),
            // Semitones and cents both go to 0 (SPEC-PLAY-030 AC3).
            Gesture::Reset => acts.push(Action::PitchReset),
            Gesture::Typed(text) => {
                let (d, msg) = pitch_typed(view.pitch, &text, cents);
                acts.extend(d.filter(|d| *d != 0).map(Action::PitchStep));
                if let Some(m) = msg {
                    view.msg = m;
                }
            }
        }
    }
    for a in acts {
        dispatch(view, engine, a);
    }
}

fn bpm_field(ui: &mut egui::Ui, view: &mut View, engine: &Engine, t: &Tokens) {
    let bpm = view.aux.grid.map(|g| g.bpm());
    let bpm_name = tr!("value-bpm");
    let f = Field {
        name: &bpm_name,
        text: bpm.map_or("--".into(), |b| format!("{b:.1}")),
        is_default: bpm.is_none(),
        badge: tr!("value-bpm-badge"),
        dial: None,
    };
    let mut cmds = Vec::new();
    let mut acts = Vec::new();
    for g in field(ui, &f, t) {
        let to = match g {
            Gesture::Step { dir, fine } => {
                bpm.map(|b| b + f64::from(dir) * if fine { 0.1 } else { 1.0 })
            }
            Gesture::Typed(text) => text.trim().parse::<f64>().ok().filter(|b| b.is_finite()),
            Gesture::Reset => {
                acts.push(Action::ClearGrid);
                None
            }
            Gesture::Drag(_) => None,
        };
        if let Some(b) = to {
            let p = Prompt {
                kind: PromptKind::Bpm,
                buf: format!("{b}"),
            };
            cmds.extend(commit(view, p));
        }
    }
    if ui
        .add(egui::Button::new(tr!("value-tap")).min_size(egui::Vec2::splat(MIN_CONTROL)))
        .clicked()
    {
        acts.push(Action::Tap);
    }
    send_all(view, engine, cmds);
    for a in acts {
        dispatch(view, engine, a);
    }
}

/// The practice row: speed (dial, field, quick buttons), pitch and tempo.
pub fn show_practice(ui: &mut egui::Ui, view: &mut View, engine: &Engine, t: &Tokens) {
    // Wraps onto a second line when the window is narrow (800 px, SPEC-GUI-001 AC2).
    ui.horizontal_wrapped(|ui| {
        speed_field(ui, view, engine, t);
        ui.separator();
        pitch_field(ui, view, engine, t, false);
        pitch_field(ui, view, engine, t, true);
        ui.separator();
        bpm_field(ui, view, engine, t);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_scale_is_symmetric_about_100() {
        assert!((speed_to_unit(100.0) - 0.5).abs() < 1e-12);
        let (lo, hi) = (speed_to_unit(50.0), speed_to_unit(200.0));
        assert!(((0.5 - lo) - (hi - 0.5)).abs() < 1e-12);
        for p in [20.0, 37.5, 50.0, 100.0, 133.0, 200.0] {
            assert!((unit_to_speed(speed_to_unit(p)) - p).abs() < 1e-9, "{p}");
        }
        // The whole range 20..200 fits on the scale.
        assert!(speed_to_unit(20.0) >= 0.0 && speed_to_unit(200.0) <= 1.0);
    }

    #[test]
    fn typed_speed_syntax() {
        for t in ["75", "75%", "0.75", "0.75x"] {
            assert_eq!(speed_typed(100.0, t).0, Some(-25.0), "{t}");
        }
        assert_eq!(speed_typed(100.0, "1").0, Some(0.0));
    }

    #[test]
    fn typed_speed_is_clamped_with_a_message() {
        let (d, m) = speed_typed(100.0, "900");
        assert_eq!(d, Some(100.0)); // 200%
        assert!(m.expect("message").contains("out of range"));
        let (d, m) = speed_typed(100.0, "abc");
        assert_eq!(d, None);
        assert!(m.is_some());
    }

    #[test]
    fn typed_pitch_fields() {
        let cur = Pitch::from_parts(2, 10).value;
        // semitone field: bare number sets semitones, cents stay
        assert_eq!(pitch_typed(cur, "-3", false).0, Some(-500));
        // cents field: bare number sets cents, semitones stay
        assert_eq!(pitch_typed(cur, "-25", true).0, Some(-35));
        // a full value replaces both
        assert_eq!(pitch_typed(cur, "-2st+15c", false).0, Some(-395));
        // clamped to +-12 st +50 c
        let (d, m) = pitch_typed(cur, "40", false);
        assert_eq!(d, Some(1000));
        assert!(m.is_some());
    }
}
